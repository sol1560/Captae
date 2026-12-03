#!/bin/sh
# Cloudflare Containers 上的启动脚本：
#   1. 把素材库从 R2 取回来（磁盘是临时的，实例睡了再醒就是全新的）。缩略图、素材文件不取，留在 R2 里用到再取
#   2. 用 Litestream 把服务器带起来：运行时库的改动持续复制到 R2
#   3. 收到 SIGTERM（tini 转过来）：Litestream 先让服务器退出，再做最后一次同步，然后自己退出
# 到 R2 的读写都经 http://s3.captae（外面那个 Worker 的网关），容器里没有任何密钥。
set -u
DB=/data/data/library.sqlite
CFG=/opt/captae/litestream.yml
LS=/opt/captae/litestream
ms() { date +%s%3N; }
mkdir -p /data/data
T0=$(ms)

# ---- 1. 取回库。-if-replica-exists：R2 里还没有（第一次启动）不算错，起一个空的。
# 取回走只读的那个地址（列目录快，见 litestream.yml）；CAPTAE_RESTORE_PLAIN=1 时走平常的地址（排查、对比用）
if [ "${CAPTAE_RESTORE_PLAIN:-}" = 1 ]; then export CAPTAE_DB_ENDPOINT=http://s3.captae; else export CAPTAE_DB_ENDPOINT=http://db-restore.captae; fi
RC=1
TRY=0
if [ -f "$DB" ]; then
  RC=0
else
  while [ "$TRY" -lt 4 ]; do
    TRY=$((TRY + 1))
    "$LS" restore -if-replica-exists -config "$CFG" "$DB" && RC=0 && break
    echo "[captae] 第 $TRY 次没把素材库取回来，过一会儿再试" >&2
    # 取到一半的不留
    rm -f "$DB" "$DB-wal" "$DB-shm" "$DB.tmp"
    sleep "$TRY"
  done
fi
if [ "$RC" -ne 0 ]; then
  # 取不回来就不启动：拿一个空的库起来，Litestream 会把空库当成新的一份复制上去，原来的数据就接不上了
  echo "[captae] 素材库取不回来（到 R2 的网关不通？），不启动。实例下次被叫醒时会再试" >&2
  exit 70
fi
T1=$(ms)
SIZE=$(stat -c %s "$DB" 2>/dev/null || echo 0)
echo "[captae] 取回素材库用了 $((T1 - T0)) 毫秒（$SIZE 字节，试了 $TRY 次）"
# 记给服务器（「忙不忙」的回答里带着，外面的 Worker 记启动用了多久时用）
export CAPTAE_BOOT_NOTE="{\"restoreMs\":$((T1 - T0)),\"dbBytes\":$SIZE,\"tries\":$TRY,\"via\":\"$CAPTAE_DB_ENDPOINT\"}"
# 之后的复制走平常的地址
export CAPTAE_DB_ENDPOINT=http://s3.captae

# ---- 2. 服务器的环境：库有 Litestream 在复制（退出时不自己并预写日志）；收尾留 1.2 秒，剩下的给 Litestream 的最后一次同步
export CAPTAE_DB_REPLICATED=1
export CAPTAE_QUIT_MS="${CAPTAE_QUIT_MS:-1200}"

# ---- 3. 带起来。exec：Litestream 接着当这个脚本的进程，SIGTERM 直接到它
exec "$LS" replicate -config "$CFG" -exec /opt/captae/captae-server
