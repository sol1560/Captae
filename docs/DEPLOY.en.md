# Self-hosting Captae server

[中文](DEPLOY.md)

Captae server is the web version of Captae: one program running on your own machine or on a cloud platform. You open it in a browser, downloads are stored on the server, and you watch, trim and convert them in the browser.
There is exactly one owner (you); it has no multi-user mode. The interface is the same one the desktop app uses.

This document covers how to get it running and how to keep it safe on the public internet. Structure and implementation are in `docs/DESIGN.md`, section 17.

## Contents

1. [Which option to pick](#choose)
2. [Docker (NAS, VPS, your own computer)](#docker)
   - [Giving it https](#https): [reverse proxy](#reverse-proxy), [Cloudflare Tunnel](#cloudflare-tunnel), [Tailscale](#tailscale), [local network only](#lan)
   - [Mounting your own folder](#bind-mount), [common NAS pitfalls](#nas), [keeping it away from your local network](#egress), [storing files in object storage](#object-storage)
3. [Railway](#railway)
4. [Cloudflare](#cloudflare)
5. [First run](#first-run)
6. [Two images: speech to text and visual search](#speech-to-text)
7. [Proxy](#proxy)
8. [Environment variables](#env)
9. [Updating and backing up](#update)
10. [Recovering sign-in](#reset-login)
11. [Connecting the browser extension](#extension)
12. [Security: what it defends against, what it doesn't, what's on you](#security)
13. [Building the image yourself](#build)
14. [Connecting your phone](#phone)

<a id="choose"></a>

## 1. Which option to pick

| | Docker | Railway | Cloudflare |
|---|---|---|---|
| Good for | You have a NAS, a VPS or a computer that's always on | You don't want to look after a machine | You don't want to look after a machine and use it lightly (it sleeps when idle, and a sleeping container isn't billed) |
| Cost | Nothing if you already have the machine | Hobby plan, $5 a month including $5 of usage; anything above that is billed by usage | Workers Paid, $5 a month; a dollar or two more with heavier use, worked out in [section 4](#cloudflare) |
| https | You set it up (three ready-made ways below, two of them free) | Built in | Built in |
| Where data lives | Your disk | A platform volume (5 GB by default on Hobby, can be enlarged) | Your own R2 bucket (the first 10 GB each month are free) |
| Outbound address | A home connection is best: video sites rarely ask it to verify | A data-center address; some sites will ask for verification and you may need a [proxy](#proxy) | A data-center address, as on Railway |
| Limits | You update and back up yourself | A few seconds of downtime on each redeploy; a file uploaded from the browser has to finish within 5 minutes | A few seconds' wait on the first visit after it sleeps; one file is limited by the scratch disk (about 7 GB); browser uploads up to 95 MB |

Images are published for amd64 and arm64 (x86 Synology and QNAP models, Raspberry Pi 4 / 5, Docker on Apple Silicon) and are based on Debian 12.
Requirements: 1 core and 512 MB of memory are enough to download and play; 2 cores are better if you convert or burn in subtitles. For the `full` image with speech to text and visual search, plan for 2 GB of memory or more.

<a id="docker"></a>

## 2. Docker (NAS, VPS, your own computer)

You need Docker and Compose (`docker compose version` prints a version).

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/compose.yaml
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

The last command prints a line `CAPTAE_CLAIM_CODE=XXXX-XXXX-XXXX-XXXX`. That is the claim code. Open `http://localhost:8787` in a browser **on that machine** and follow [First run](#first-run).

Started this way, the server is only reachable from that machine (the port is bound to `127.0.0.1`). To open it from a phone or another computer, read on.

Every setting in `compose.yaml` has a comment next to it. The ones people change most:

| To do this | Change |
|---|---|
| Use the image with speech to text and visual search | `image:` to `ghcr.io/sol1560/captae-server:full` ([section 6](#speech-to-text)) |
| Change the public address | `CAPTAE_ORIGIN`; it has to match the browser's address bar exactly (scheme, host, port) |
| Keep data in a folder you choose | `volumes:` ([Mounting your own folder](#bind-mount)) |
| Let the local network connect directly | `ports:` to `"8787:8787"` ([Local network only](#lan)) |
| Port 8787 is taken by something else | The left-hand number in `ports:`, e.g. `"127.0.0.1:18787:8787"`, and `CAPTAE_ORIGIN` to match: `http://localhost:18787` |

<a id="https"></a>

### 2.1 Giving it https

**Why https is required**: Captae signs you in with passkeys (your device's fingerprint, face or screen lock; there is no password to guess). Browsers only offer passkeys on https pages and on `http://localhost`.
On an address like `http://192.168.1.20:8787` the feature simply isn't there. Captae says so on the page and gives you three ways forward: set up https, use an access password instead, or open it with localhost on that machine.

Each of the three https setups below has a complete `compose.yaml` in `deploy/docker/examples/`; copy it, fill in two or three values and it runs. All three set `CAPTAE_ORIGIN` to the https address
and set `CAPTAE_TRUST_PROXY=1` (sign-in rate limiting is per source address; behind a proxy you have to tell Captae, otherwise everyone looks like the proxy's one address).

<a id="reverse-proxy"></a>

#### Reverse proxy (Caddy, automatic certificates)

Good for: a VPS with a public IP, or a home connection with a public IP and ports 80 and 443 forwarded on the router. You need a domain with an A / AAAA record pointing at the machine.

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/caddy
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o Caddyfile $B/Caddyfile
echo 'CAPTAE_DOMAIN=captae.example.com' > .env      # your domain
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

Open `https://captae.example.com`. Caddy requests and renews the certificate from Let's Encrypt; the first time takes ten seconds or so.

If you already run Nginx, Traefik or your NAS's built-in reverse proxy, forward requests to `http://127.0.0.1:8787`. Five things to get right:

- Forward WebSocket (the `/events` path; in Nginx, add `proxy_http_version 1.1` and the `Upgrade` and `Connection` headers).
- Don't cache and don't buffer whole responses (Nginx: `proxy_buffering off; proxy_request_buffering off;`), or playback and uploads of large files stall.
- Lift the upload size limit (Nginx defaults to 1 MB: `client_max_body_size 0;`). Captae enforces its own limit.
- Pass the source address in `X-Forwarded-For` and **overwrite** whatever the client sent in that header (Nginx: `proxy_set_header X-Forwarded-For $remote_addr;`).
  Captae takes the rightmost entry; `CAPTAE_TRUST_PROXY` is the number of proxies of your own in front of it.
- Raise the read timeout (Nginx defaults to 60 seconds; `proxy_read_timeout 3600s;` is a good value). Converting, exporting and generating subtitles are each one request that only answers when the work is done, and a proxy that gives up first drops the connection.
  When that happens the page follows the background task and still gets the result, so it doesn't count as a failure; but testing the proxy, checking subscriptions and updating the download engine are not background tasks and show an error on timeout.

<a id="cloudflare-tunnel"></a>

#### Cloudflare Tunnel

Good for: a NAS at home with no public IP, when you don't want to open ports on the router. You need a Cloudflare account (the free plan is fine) and a domain managed by Cloudflare.

1. Cloudflare dashboard › Zero Trust › Networks › Tunnels › Create a tunnel, pick Cloudflared, give it a name and copy the token.
2. Add a Public Hostname to the tunnel: hostname `captae.yourdomain`, Service HTTP, URL `captae:8787`.
3. On the machine:

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/cloudflare-tunnel/compose.yaml
printf 'CAPTAE_DOMAIN=captae.example.com\nTUNNEL_TOKEN=paste-the-token\n' > .env && chmod 600 .env
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

Open `https://captae.example.com`.

Good to know: on the free plan a single request body is limited to 100 MB, so files **uploaded from the browser** can't be larger than that (having the server download something, and playing it in the browser, are not affected).
Cloudflare's terms discourage pushing large amounts of video through its network; one person watching is generally fine, but for heavy use switch to the reverse proxy above or Tailscale below.
Cloudflare's proxy and Tunnel wait at most 100 seconds for a response, and the free plan can't change that: when converting, exporting or generating subtitles takes longer, the request is dropped, the page follows the background task and still gets the result, and it doesn't count as a failure;
testing the proxy, checking subscriptions and updating the download engine are not background tasks and show an error past 100 seconds.
For this option the authors have only checked that the configuration is well-formed; no real tunnel was opened.

<a id="tailscale"></a>

#### Tailscale

Good for: a handful of your own devices, when you don't want it on the public internet at all. Outsiders can't even reach the address. You need a Tailscale account with MagicDNS and HTTPS Certificates turned on in the admin console's DNS page.

1. Tailscale admin console › Settings › Keys › Generate auth key, and copy it.
2. The top of the DNS page shows your tailnet name, something like `tail1234.ts.net`.
3. On the machine:

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/tailscale
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o serve.json $B/serve.json
printf 'TS_AUTHKEY=tskey-auth-paste\nCAPTAE_DOMAIN=captae.tail1234.ts.net\n' > .env && chmod 600 .env
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

On a device with Tailscale installed, open `https://captae.tail1234.ts.net`. This option, too, has only had its configuration checked; it was not run against a real tailnet.

<a id="lan"></a>
<a id="password"></a>

#### Local network only: localhost and the access password

- **On the machine running Captae**: open `http://localhost:8787` and passkeys work. `http://127.0.0.1:8787` does not (browsers accept the name localhost, not the number); the page tells you to switch to localhost.
- **From another device on the local network**, at `http://192.168.x.x:8787`: passkeys are unavailable. To use it this way, turn on the access password:

  ```yaml
      ports:
        - "8787:8787"
      environment:
        CAPTAE_ORIGIN: http://192.168.1.20:8787     # this machine's address on the local network
        CAPTAE_ALLOW_PASSWORD: "1"
  ```

  After `docker compose up -d`, get in with the claim code and set an access password of at least 12 characters.

Over http the access password travels in **plain text**; anyone on the same network can capture it. Use this only on your own home network. To connect from outside, set up any of the https options above and then add a passkey under Settings › Passkeys.
The access password has no recovery codes. If you forget it, the only way back is [Recovering sign-in](#reset-login).

<a id="bind-mount"></a>

### 2.2 Mounting your own folder

By default data lives in the Docker named volume `captae-data`. To keep it in a folder you choose (a shared folder on a NAS, say, so downloads also show up in the file manager), replace `volumes:` with:

```yaml
    volumes:
      - /volume1/docker/captae:/data
```

Inside the container Captae runs as a regular user (uid 10001, gid 10001), not root. It needs write access to the mounted folder. Pick one of:

```sh
# Option 1: make 10001 the folder's owner
sudo chown -R 10001:10001 /volume1/docker/captae
```

```yaml
    # Option 2: run the container as the folder's owner (the id command shows your uid and gid)
    user: "1026:100"
```

If the folder isn't writable Captae exits at startup (the compose file restarts it automatically, so `docker compose ps` shows it restarting over and over), and the last line of `docker compose logs captae` says which folder and how to fix it. With option 2, downloaded and converted files belong to that user, so you can manage them on the NAS yourself.

What's in the folder: `data/` (the library `library.sqlite`, settings, queue, thumbnails, the self-updated download engine, models), and `Movies/`, `Music/`, `Pictures/` (downloaded files; saved web pages go in `Documents/`, created when first needed).

<a id="nas"></a>

### 2.3 Common NAS pitfalls

These were verified by simulation in Docker on a Mac (non-root user, folder permissions, arm64, memory limits). **They were not tried on a real Synology or QNAP.**

- **Pasting compose into the UI**: Synology's Container Manager and QNAP's Container Station both let you create a "project" from a compose file. Use the one above.
- **Folder permissions**: a shared folder created in the NAS file manager usually belongs to root or to the user you're logged in as, and 10001 inside the container can't write to it. See the [previous section](#bind-mount).
  Synology shared folders also have their own permission layer (ACLs). If it still can't write after `chown`, give the matching user read/write access to the folder in Control Panel, or use option 2.
- **Architecture**: x86 models use the amd64 image, ARM models (Raspberry Pi, some entry-level NAS units) use arm64; `docker compose pull` picks the right one. 32-bit ARM machines are not supported.
- **Low memory**: idle, Captae itself uses a dozen or so MB. Downloading from sites like YouTube, the download engine briefly needs 100–200 MB; converting or burning in subtitles, ffmpeg needs another 100–200 MB.
  With less than 1 GB of memory Captae makes ffmpeg use fewer threads (slower, but a many-core machine won't run out of memory). Measured with a 384 MB limit: downloading, converting and burning subtitles into a 720p video all complete. At 256 MB they also completed, but the system killed a process along the way. Leave it 512 MB or more.
  If you're worried about it squeezing out other services on the NAS while converting a large video, add `mem_limit: 768m` to the compose file.
- **Disk sleep**: Captae looks at due subscriptions every ten minutes and checks for a new download engine once a day, so the disk holding its data probably won't sleep for long.
- **Power loss, forced shutdown**: on a normal stop (`docker compose stop`, shutting the NAS down) downloads in progress are noted and continue by themselves at the next start. After a hard power cut they sit at "Paused"; click Resume to continue.

<a id="egress"></a>

### 2.4 Keeping it away from your local network

When someone hands you a link to download, that link can point at things on your local network (the router's admin page, the NAS's API, a cloud host's metadata address). Captae blocks such addresses itself (it decides after resolving to an IP, and checks again after redirects).
But it has no say over redirects that yt-dlp and ffmpeg in the download engine follow on their own; see "What it doesn't defend against" under [Security](#security).

The backstop is to make the container unable to reach the local network at all. `deploy/docker/examples/egress-proxy/` is a setup that has been verified: Captae's container sits on a Docker network with no way out,
all outbound requests go through a proxy (squid), the proxy resolves host names on its side, and anything headed for a private, loopback or metadata address is refused.

```sh
mkdir captae && cd captae
B=https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/examples/egress-proxy
curl -fsSL -o compose.yaml $B/compose.yaml
curl -fsSL -o squid.conf $B/squid.conf
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE
```

On the Proxy step of the first run, enter `http://egress:3128` and click Test. Without it nothing downloads (the container has no route out by itself).
This example only handles outbound traffic; add https in front as in 2.1 (the top of its `compose.yaml` says how to combine them).

At home, used only by you, with links you found yourself: you can skip this. On the public internet, or with unprotected services on your local network: do it.

<a id="object-storage"></a>

### 2.5 Storing files in object storage

Downloaded files go into the data volume by default. They can go to S3-compatible object storage instead (Cloudflare R2, Backblaze B2, MinIO…), for a machine with a small disk or when you want the files off that machine. Add to `environment:` in the compose file:

```yaml
      CAPTAE_S3_BUCKET: captae                                         # bucket name; create it first
      CAPTAE_S3_ENDPOINT: https://<account-id>.r2.cloudflarestorage.com  # the storage API endpoint
      CAPTAE_S3_ACCESS_KEY_ID: <access key id>
      CAPTAE_S3_SECRET_ACCESS_KEY: <secret access key>
```

The region defaults to `auto` (what R2 uses); for MinIO also set `CAPTAE_S3_REGION: us-east-1`. The other switches (key prefix, part size, how long timed links last) are in `docs/DESIGN.md` 17.2.

- **You still need the data volume**: the library, thumbnails and scratch space are on it. A file is uploaded once it's downloaded and processed, and the local copy is deleted; it's fetched back for converting, editing or subtitles and cleared ten minutes after its last use. A small disk is enough, but one file can't be larger than the free space.
- **The browser must be able to reach the storage endpoint**: playback and "Download to this device" have the browser fetch from object storage directly with a timed link (valid 6 hours by default), not through Captae.
  If the server talks to an internal address (such as `http://minio:9000`), also set `CAPTAE_S3_PUBLIC_ENDPOINT` to the address browsers should use.
- **Already running on a local volume**: after adding these variables and restarting, items still stored locally are uploaded one by one in the background. The reverse (object storage back to a local volume) isn't implemented.
- **What was verified**: everything was exercised on MinIO, and on R2 through Cloudflare's Worker ([section 4](#cloudflare)). Connecting to R2, B2 or AWS S3 directly with access keys was not tried.

<a id="railway"></a>

## 3. Railway

Railway is a usage-billed hosting platform with built-in https domains, so passkeys work out of the box.

**Cost**: the Hobby plan is $5 a month and includes $5 of usage. Usage is metered per minute: memory $10 per GB per month, CPU $20 per vCPU per month, volumes $0.15 per GB per month, outbound traffic $0.05 per GB.
Idle, Captae uses a dozen or so MB of memory and next to no CPU, so most of the time you pay for the volume (about $0.75 a month for 5 GB); downloads and conversions are billed for what they actually use, and watching video in the browser is billed as traffic.
These figures are computed from Railway's published prices and were not checked against a real invoice. The free plan's volume is only 0.5 GB, which won't hold more than a few videos.

**Steps** (with the Railway CLI; `railway.ts` is Railway's project definition file and declares one service, one volume and three variables):

```sh
git clone https://github.com/sol1560/Captae && cd Captae/deploy/railway
npm install                                   # only installs Railway's definition library
railway login
railway init                                  # create an empty project
railway config apply --file railway.ts        # create the service and the volume; railway config plan previews it
railway domain --service captae --port 8787   # ask for a Railway domain with https
railway service redeploy --service captae --yes
railway logs --service captae | grep CAPTAE_CLAIM_CODE
```

Open the address `railway domain` printed and follow [First run](#first-run).
(`railway service redeploy` and `railway service restart` sometimes take a long time to return even though the platform has already finished. In another terminal, `railway deployment list --service captae` showing `SUCCESS` is enough; pressing Ctrl-C on the stuck command does no harm.) For the `full` image: `CAPTAE_IMAGE=ghcr.io/sol1560/captae-server:full railway config apply --file railway.ts`.

Without the CLI: in the Railway dashboard create a project › Deploy a Docker Image and enter `ghcr.io/sol1560/captae-server:latest`; add a volume to the service mounted at `/data`;
under Variables add `RAILWAY_RUN_UID=0`, `PORT=8787` and `CAPTAE_TRUST_PROXY=1`; under Settings › Networking, Generate Domain (port 8787).

**Things to know on Railway** (all measured on a test project):

- **`RAILWAY_RUN_UID=0` is required.** Railway mounts volumes as root, and the image's regular user can't write to them. Without it the service doesn't start and the log says the data directory `/data` isn't writable. With it, the container runs as root.
- **Get the domain first, then deploy.** Captae takes its public address from Railway's `RAILWAY_PUBLIC_DOMAIN`, and that variable only exists from the next deployment after the domain is created, which is why the steps above redeploy once after asking for the domain.
  If you later switch to your own domain, also set `CAPTAE_ORIGIN=https://yourdomain`. Passkeys are bound to the domain: after switching, sign in with a recovery code and add a new one.
- **Restarts are quick; redeploys are down for a few seconds.** A restart (`railway service restart`) came back in 3 seconds. On a redeploy or image change the old instance stops before the new one starts (a service with a volume can't run two at once), and for a few seconds the page is a 502; reload.
  Data and sign-in live in the volume and are unaffected; downloads in progress continue.
- **The outbound address belongs to a data center.** In that test it was in Singapore and could read and download from YouTube directly. Other sites, or other times, may differ; when a site asks for verification, see [Proxy](#proxy).
- **Uploads**: a file uploaded from the browser has to finish within 5 minutes (Railway's rule), so large files break on slow connections. Having the server download things itself is not limited this way.
- **Don't turn on Serverless (sleep when idle)**: asleep, subscriptions aren't checked on time and running downloads stop.
- **Deploy button**: Railway templates are created and published in its dashboard; they can't be generated from files in a repository. Once Captae's template is published the button will be in the README; until then the steps above get you the same result.

<a id="cloudflare"></a>

## 4. Cloudflare

On Cloudflare Containers, a very small Worker sits in front and the Captae server runs in a container behind it. When nobody is using it the container sleeps and isn't billed; opening the page wakes it in a few seconds.
The container's disk is temporary, so downloaded files, covers and the library all live in your own R2 bucket. The configuration and scripts are in `deploy/cloudflare/` in the repository.

If you already have a NAS and only want Cloudflare to provide https for it, use [Cloudflare Tunnel](#cloudflare-tunnel) above. That is a different thing, and it's free.

**What you need**: a Cloudflare account on Workers Paid (the free plan has no container allowance), with R2 enabled once in the dashboard. On your computer: Node.js and Docker running (`wrangler deploy` builds the image locally and pushes it).

**Cost**: Workers Paid is $5 a month and includes 25 GiB-hours of memory, 375 vCPU-minutes and 200 GB-hours of disk each month; anything above that is billed by the second
(memory $0.0000025 per GiB-second, CPU $0.00002 per vCPU-second, disk $0.00000007 per GB-second). A container is billed only while awake; after the last request it stays up for the sleep time you set (120 seconds by default) and then a bit over a minute more.
An example: the default instance type (`standard-1`, 4 GiB of memory, 8 GB of disk), opened 10 times a day for 5 minutes each, is awake about 41 hours a month and costs $1.30 (CPU mostly idle) to $2.30 (CPU busy the whole time) on top of the $5.
R2 is free for the first 10 GB each month and $0.015 per GB after that, with no charge for reading out of R2. These figures come from Cloudflare's published prices (2026-12-03) and were not checked against a real bill; the allowances are shared by the whole account.

**Steps**:

```sh
git clone https://github.com/sol1560/Captae && cd Captae/deploy/cloudflare
npm install
npx wrangler login                    # skip if you're already logged in
npx wrangler secret put SETUP_TOKEN   # optional: choose your own claim code, 16 letters or digits
npx wrangler deploy                   # 1–2 minutes the first time; it creates the R2 bucket itself
```

Open the `https://captae.<your-subdomain>.workers.dev` it prints and follow [First run](#first-run). If you didn't set `SETUP_TOKEN`, the claim code is in the Cloudflare dashboard under this Worker › Logs; look for `CAPTAE_CLAIM_CODE`.
This **doesn't need any API token or R2 access key**: the container reads and writes R2 through the Worker's binding, and no key is inside the container.
The instance type, sleep time, bucket name and using an image you built yourself are set in `wrangler.jsonc`; the table is in `deploy/cloudflare/README.md`.

**Things to know on Cloudflare** (measured on a real account, instance type `standard-1`):

- **Sleeping and waking**: while the page is open and its tab is visible the container stays awake and is billed; it sleeps once you switch tabs or minimize the browser. It doesn't sleep while a download, conversion or upload is running (a 5-minute download was not interrupted in testing).
  The first visit after it sleeps waits 1.4–9.7 seconds, usually under 2. Subscriptions are watched by a cron trigger (every 15 minutes by default), which wakes the container only when one is due.
- **One file is limited by the scratch disk**: downloads, merges and conversions happen on the container's temporary disk and are then uploaded to R2. `standard-1` had 7.46 GB free in testing; merging audio and video needs room for the separate parts and the result together. When there isn't enough, the task says how much it needs and how much is left.
- **Browser uploads up to 95 MB**: Cloudflare caps a request body at 100 MB, so the page stops larger files before sending. Having the server download from a link is not limited this way.
- **Passkeys are bound to the domain**: after moving from the `workers.dev` address to your own domain, sign in with a recovery code and add a passkey under the new domain. Save the recovery codes during first-run setup. (Changing domains was not tested.)
- **A hard stop loses the last moment**: when the platform puts it to sleep normally it gets notice and nothing is lost. A stop without notice can lose up to the last second written to the library; a running download is still listed, but its partial data is gone and it starts over when the container comes back.
- **Things that stay on the temporary disk**: cloned sites and exported subtitle and transcript files are not uploaded to R2 and are gone once the container sleeps (per-line subtitles are in the library and unaffected).
- **The download engine doesn't update itself in the container** (an update wouldn't survive): it's updated with a new image. The default image is used, without speech to text or visual search; `full` was not tried, and its models would sit on the temporary disk and be downloaded again on every wake.
- **Instance types**: `basic` (1 GiB of memory, 4 GB of disk) is cheaper and enough for one download at a time; `lite` (256 MiB) doesn't work.

**Updating**: when there's a new image, run `npx wrangler deploy` again. A running container isn't replaced right away; it uses the new image the next time it wakes.

**Removing it**: `npx wrangler delete` removes the Worker (and its cron trigger); the container application, the image in the registry and the R2 bucket are deleted separately. A running container doesn't stop right away (it ran for about two more minutes in testing, still writing to the bucket), so wait for it to stop before emptying and deleting the bucket.

<a id="first-run"></a>

## 5. First run

1. **Claim.** The page asks for the claim code: the string after `CAPTAE_CLAIM_CODE=` in the startup log (16 characters, case-insensitive). It proves you are the person who deployed this server, so nobody can open the address first and take it.
   After 10 wrong tries a new one is issued (again in the log). To choose the claim code yourself, set `CAPTAE_SETUP_TOKEN` when deploying.
   **Don't show the log to anyone before you've claimed the server.**
2. **Create passkey.** Click once; the browser opens the system dialog and you confirm with a fingerprint, face or screen lock. The passkey is bound to the current domain.
3. **Save the recovery codes.** You get 8 recovery codes, each usable once: they sign you in when you change devices or lose the passkey. Put them in a password manager or write them down; you can't continue until you tick "Saved them".
4. **Proxy** (can be skipped). Only needed when the server is in a data center and video sites ask for verification; see [Proxy](#proxy).
5. You're in.

On other devices later: open the address, sign in once with a recovery code, and add a passkey for that device under Settings › Passkeys.

<a id="speech-to-text"></a>
<a id="variants"></a>

## 6. Two images: speech to text and visual search

| Tag | What it has | Download size | Installed size |
|---|---|---|---|
| `latest` (or a version such as `1.0.0`) | Downloading, playback, converting, trimming, site subtitles, burning in subtitles (with CJK fonts) | amd64 about 236 MB, arm64 about 227 MB | amd64 about 560 MB, arm64 about 530 MB |
| `full` (or `1.0.0-full`) | Also **speech to text** (subtitles recognized on the server for videos that have none) and **visual search** (find a frame by describing it) | amd64 about 383 MB, arm64 about 342 MB | amd64 about 1040 MB, arm64 about 870 MB |

The default image leaves these two out because they need Python and several large libraries, and small machines mostly can't run them anyway. When Settings › Subtitles says "Speech to text isn’t installed on this server", you're on the default image.

**Switching to `full`**: change the image tag and redeploy once. Your data is untouched.

```sh
# Docker: in compose.yaml change image: to ghcr.io/sol1560/captae-server:full, then
docker compose pull && docker compose up -d
```

Things to know about `full`:

- **Models are not in the image.** They're downloaded to the data volume on first use: the speech-to-text model depends on the size you choose in Settings, from 75 MB (tiny) to 3 GB (large); the visual-search model is about 785 MB.
- **Speech to text** runs on the CPU. A 19-second video with the tiny model took 11 seconds the first time (including the model download) and 1 to 2 seconds after that. Larger models need several GB of memory and are much slower.
- **Visual search** is off by default (indexing is CPU-heavy and slows everything else on a small machine). Turn it on and download the model under Settings › Search. With both of its models loaded it uses around 800 MB of memory.
  On arm64 machines this model's results are slightly off for some frames (compared with other platforms); most searches are unaffected. After downloading the model Captae checks it once, and if the check fails it says so in Settings and shows no frame results.
- Plan for 2 GB of memory or more.

<a id="proxy"></a>

## 7. Proxy

The proxy the server uses when reading and downloading video. Enter it at step four of the first run, or change it later under Settings › Network.

- Format: `http://host:port` or `socks5://host:port`; with credentials, `http://user:password@host:port`.
- Test does three things in order: connects to the proxy itself, asks where the exit is (shows the IP and country), and reads one public YouTube video the same way a download would. Clicking Test with no proxy filled in tests the server's direct connection.
- The password is stored on the server, sent back to the page as `***`, and never logged.

**When you need one**: on data-center addresses (cloud hosts, Railway, Cloudflare) and on exits in some countries, sites may refuse to serve or ask for verification first. If the same link downloads at home and not on the server, this is most likely why.
Two cases hit while writing this document: `download.blender.org` answered one US exit with a human-verification page (HTTP 403) and worked from a different exit; some bilibili videos are only viewable from certain regions.
Captae puts the site's own words in the task's log, so you can tell it's this kind of problem.

**Limits with a socks proxy**: direct file links are downloaded by Captae's own downloader (which speaks socks) and site videos by yt-dlp (which does too).
Operations where ffmpeg has to read from the network itself, such as downloading only part of a video, don't support socks; they fail with a clear error rather than quietly bypassing the proxy. Use an http proxy if you have the choice.

<a id="env"></a>

## 8. Environment variables

All configuration is through environment variables (in Docker, under `environment:` in the compose file; on Railway, the service's Variables). The object storage ones are in [section 2.5](#object-storage).

| Variable | Default | Meaning |
|---|---|---|
| `CAPTAE_ORIGIN` | none | The public address, e.g. `https://captae.example.com`. Must match the browser's address bar exactly. If unset, Railway's `RAILWAY_PUBLIC_DOMAIN` is used; with neither, it's derived from each request's Host. **On the public internet, set it to a fixed value** |
| `CAPTAE_SETUP_TOKEN` | none | A claim code you choose (16 letters or digits). When set, it is no longer printed in the log |
| `CAPTAE_ALLOW_PASSWORD` | off | `1`: allow the access password ([Local network only](#lan)) |
| `CAPTAE_TRUST_PROXY` | `0` | How many reverse proxies of your own are in front. `0`: the source address is the connecting peer; `n`: take the n-th entry from the right of `X-Forwarded-For`. Don't set it when there is no proxy in front, or others can forge their source address and get around sign-in rate limiting |
| `CAPTAE_RESET_LOGIN` | none | For recovering sign-in, see [section 10](#reset-login). **Remove it once used** |
| `CAPTAE_UPLOAD_MAX_MB`, `CAPTAE_UPLOAD_TOTAL_MB` | `4096`, `8192` | Uploads from the browser: the largest single file, and the most that may be in flight at once |
| `CAPTAE_HOME` | `/data` | The data directory. Already set in the image; normally leave it alone |
| `CAPTAE_LISTEN` | `0.0.0.0:$PORT`, or 8787 when `PORT` is unset | The listen address. Honors the platform's `PORT` |
| `CAPTAE_LOG` | `info` | Log verbosity (`debug`, `info`, `warn`) |
| `CAPTAE_DEPLOY` | automatic | `docker` / `railway` / `cloudflare`; only decides which "how to update" text Settings › About shows. Normally unset |
| `CAPTAE_BROWSER` | none | Path to a headless browser (a fallback way of reading a few sites; the image doesn't include a browser) |
| `CAPTAE_SUBS_EVERY_SECS` | `600` | How often to look at due subscriptions |

The image also sets a few that you shouldn't change: `CAPTAE_WEB_DIR`, `CAPTAE_SIDECAR_DIR`, `CAPTAE_IMAGE`, `XDG_CACHE_HOME`, `DENO_DIR`, `MALLOC_MMAP_THRESHOLD_`.

<a id="update"></a>
<a id="backup"></a>

## 9. Updating and backing up

**Updating Captae**: Check for updates under Settings › About tells you whether there's a new version. The container doesn't replace its own image; you do:

```sh
docker compose pull && docker compose up -d
```

Railway: `railway service redeploy --service captae --yes --from-source`, or click Redeploy in the dashboard.
Data lives in the volume and is unaffected; you stay signed in; downloads in progress pause briefly and then continue by themselves. To stay on one version, change the image tag from `latest` to a specific version number.

**The download engine updates itself**: video sites change often, and yt-dlp releases often to keep up. Captae checks once a day. When there's a new version it downloads it to the data volume (`data/engines/`), verifies the official signature, and tries reading one video; only if all of that passes does it switch over.
Otherwise it keeps using the old one. You don't need to do anything, and after an image change the updated copy in the data volume is still the one in use.

**Backing up**: all state is in the data volume (or the folder you mounted). Stop, then make an archive:

```sh
docker compose stop
docker run --rm -v captae-data:/data:ro -v "$PWD":/backup debian:bookworm-slim \
  tar -C /data -czf /backup/captae-backup.tgz .
docker compose start
```

(The volume's name is fixed in `compose.yaml`: it is always `captae-data`. If you mounted your own folder, just copy that folder.)

Stopping first makes sure the library file is complete: on a normal stop Captae merges pending changes back into `library.sqlite`. If you only want the sign-in data and library records and not the videos themselves, the `data/` subfolder is enough.

**Restoring**: unpack the archive into a new volume or folder and start with the same `CAPTAE_ORIGIN`.

```sh
docker compose down
docker run --rm -v captae-data:/data -v "$PWD":/backup debian:bookworm-slim \
  sh -c 'rm -rf /data/* && tar -C /data -xzf /backup/captae-backup.tgz'
docker compose up -d
```

**Treat backups as secrets**: they contain the sign-ins you sent to the server for various sites (in plain form, because downloads need them), the proxy password, and your AI model key.

<a id="reset-login"></a>

## 10. Recovering sign-in

You lost the passkey and used up the recovery codes, or forgot the access password: you reset by proving you are the person who can change this server's configuration.

1. Add an environment variable to the service: `CAPTAE_RESET_LOGIN=all` (clears passkeys, recovery codes, the access password, every signed-in device and every connected browser extension) or `CAPTAE_RESET_LOGIN=password` (clears only the access password).
2. Restart (`docker compose up -d`). The log prints a claim code again.
3. **Remove the environment variable and restart once more.** If you leave it in place it clears everything at every start, and the sign-in you just set up is gone at the next restart.
4. Get in with the claim code and go through [First run](#first-run) again.

Library items, settings and signed-in sites are untouched.

<a id="extension"></a>

## 11. Connecting the browser extension

Captae's browser extension can connect to your server: click on a web page and the **server** downloads it. It can also hand one site's sign-in to the server (the server has no sign-in window, and videos that need an account depend on this).

Connecting involves no passwords to copy: the extension opens a confirmation page on the server, you (already signed in) click Allow, and the extension receives a token of its own. That token can do five things only:
add download tasks, see the tasks it added, cancel the tasks it added, ask whether a video has been downloaded before, and hand over the sign-in for one site. It cannot read your library, your settings or other sites' sign-ins.
Connected extensions are listed on the server's Browser extension page, and you can disconnect them at any time.

- **Only click Allow when you started the connection from the extension yourself.** If someone sends you a link to a confirmation page and you click it, you've given them that token.
  The confirmation page and the extension panel each show a **pairing code**: for a connection you started, the two are the same; for a link someone sent you, your panel shows no such code.
- You can also hand over sign-ins without the extension: export a site's cookies to `cookies.txt` with a browser add-on, then upload it under Settings › Signed-in sites.

**How to connect** (once per browser):

1. Install the Captae extension in that browser (if Captae is installed on the computer you already have it; see "Install the browser extension" in the README). Using only the server, without Captae on the computer, works too.
2. Click the Captae icon in the toolbar, click "Connect my Captae server", enter the server's address (the one in your browser's address bar, for example `https://captae.example.com`) and click "Connect". A 6-character pairing code appears in the panel.
3. Click "Open the server's page". Sign in on the page that opens and compare its pairing code with the one in the panel: click "Allow" if they match, "Don't allow" if they don't.
4. Open the panel again. If it shows the server's address and free space, you're connected. After you click "Allow" the extension waits up to 10 minutes; after that, click "Connect" in the panel again.

**Once connected**:

- **Where downloads go**: under "Download to" in the panel choose "This computer" or "My server". It's remembered, and the last line of the quality menu on web pages says where this download will go.
  Without Captae on the computer, the server is the only choice. If you chose the server and it can't be reached, downloads fall back to this computer and the panel says which server is unreachable.
- **Handing over a sign-in**: on a page of the site in question open the panel, click "Send…" in the "Send my sign-in for this site to the server" row, read what the confirmation says (what is sent, to whom, what for), then click "Send to server".
  Only cookies under that one site's domain are sent, and you can delete them under Settings › Signed-in sites on the server. Downloads sent to the server never carry your browser's sign-in on their own; you have to hand it over first.
- **Disconnecting**: on the server's Browser extension page click "Remove" next to that browser. Its token stops working at once and the panel says the server removed this browser's connection.
  "More › Disconnect this server" in the panel only deletes the token from this browser; the entry on the server still has to be removed there.
- Send to AI, saving pages into the Library, cloning sites and reading the size of each quality are still done by Captae on the computer. With only the server, the menu offers the common qualities and the server picks the closest.

It also connects when the server's address is a plain `http://` address on your local network (a NAS without https): the extension's background script requests that address directly, without the restrictions web pages have.
But the token and any sign-in you hand over then cross the network unencrypted, so only do this on your own home network; away from home, set up https first ([2.1](#https)).

<a id="security"></a>

## 12. Security: what it defends against, what it doesn't, what's on you

The situation assumed: the server is on the public internet and has one owner. An attacker knows the address, can send any request, can lure you into clicking links and opening web pages, and can get you to download a link of their choosing. They cannot get at the server's environment variables, logs or data volume.

### What it defends against

| What they want | How Captae stops it |
|---|---|
| Claim the server before you do | The claim code exists only in the startup log (or is one you set); after 10 wrong tries it is replaced; attempts are rate-limited per source address |
| Guess their way in | A passkey has nothing to guess. Recovery codes are random and the access password is at least 12 characters; both are stored only as hashes (argon2id); 5 failures from one source within 15 minutes lock it out, for longer each time |
| Steal your session | The session cookie can't be read by page scripts (HttpOnly), isn't sent with requests coming from other sites (SameSite=Strict), and under https only travels over https (Secure); the server stores only its hash; pages may only run their own scripts |
| Make requests as you from another site | The cookie rules above, plus an Origin check on every request that changes something and on the event connection |
| Read things without signing in | Apart from the few addresses sign-in itself needs, everything requires a session, including the page's own files |
| Make the server read your local network or a cloud host's metadata | It decides after resolving to an IP and checks again after redirects; addresses supplied by the browser extension are always blocked. The owner can lift this for tasks they add themselves under Settings › Network |
| Have a downloaded file misbehave in your browser | Saved web pages are served in a sandbox (no access to your session); every other type that could run as a page is served as a download |
| Break the server with uploads | Only video, audio and images are accepted, with size limits; only the last segment of the file name is used; partial uploads are deleted |
| Use a leaked extension token | The token can only do the five things in the previous section, and it can be listed and disconnected |
| Use a leaked phone token | The token can only do what [Connecting your phone](#phone) lists (no settings, no deleting, no sign-ins), and it can be listed and removed; the pairing QR code expires after ten minutes, works once, and wrong guesses are rate-limited |
| Find passwords in logs or pages | The contents of site sign-ins never go to the log or back to the page; the proxy password is returned to the page as `***` |

### What it doesn't defend against

1. **Redirects followed by the download engine itself.** Captae can check the one address it hands to yt-dlp or ffmpeg, not where they go next. An address on the public internet can lead them into your local network. For the backstop see [Keeping it away from your local network](#egress).
2. **With a proxy, host names are resolved at the proxy.** Captae can then only block local IPs and local names that are written out.
3. **Whoever has the data volume has everything.** Site sign-ins are stored in plain form (downloads need them), along with the proxy password and your AI model key.
4. **Over http the access password travels in plain text.** It is only suitable for your own home network.
5. **It does not defend against being flooded.** If someone hammers the sign-in endpoints, the recovery-code and access-password endpoints get locked as a whole for a while (passkey sign-in is unaffected, so you can still get in).
6. **There is no sign-in history**, no "signed in elsewhere" notice, and nowhere that lists all signed-in devices (you can sign out the current one; changing the access password also signs out every other session that signed in with the password; or clear everything with [Recovering sign-in](#reset-login)).
7. **Vulnerabilities in the download tools themselves** (parsing a deliberately malformed media file) are outside what Captae can control. Inside the container they run as the same user as Captae. Keep the image current.
8. **Without `CAPTAE_ORIGIN` the public address is derived per request.** Someone pointing their own domain at your server can't get your session, but on the public internet set it to a fixed value.

### What's on you

- Give it https and set `CAPTAE_ORIGIN` to that address; behind a reverse proxy, set `CAPTAE_TRUST_PROXY` correctly.
- On the public internet, or with unprotected services on your local network, lock down outbound traffic as in [Keeping it away from your local network](#egress).
- Treat the data volume and backups as secrets.
- Don't show the log to anyone before claiming; remove `CAPTAE_RESET_LOGIN` once used.
- Only click Allow when you started the connection from the extension.
- Don't send a screenshot of the phone pairing QR code to anyone; keep “Let phones connect to this server” off when you don't use a phone.
- Update the image every now and then.

<a id="build"></a>

## 13. Building the image yourself

From the repository root:

```sh
deploy/docker/build.sh --platforms linux/amd64 --variants default      # just one
deploy/docker/build.sh                                                  # both architectures, both variants
```

Images are loaded into the local Docker with tags like `captae-server:<version>-amd64` and `captae-server:<version>-full-arm64`. To use one: `CAPTAE_IMAGE=captae-server:<version>-amd64 docker compose up -d`.
The first build takes around ten minutes (it compiles the Rust program and aria2); the other architecture compiles aria2 under emulation and is slower. `deploy/docker/build.sh --help` lists all options.

Third-party programs in the image and their licenses are listed in `licenses/server-image.md` (inside the image, under `/opt/captae/licenses/`).

<a id="phone"></a>

## 14. Connecting your phone

Captae on iPhone and Android can connect to your server: away from home you can still send links to the server, browse what's on it and save items to the phone. The App Store build can't download sites like YouTube by itself, so it hands those to the server.

1. Open the server's web page over its **https address** and sign in. Phones only accept https: if the server only has an address like `http://192.168.x.x:8787`, Settings › Phones shows no QR code. Follow [Giving it https](#https) first.
2. Under Settings › Phones, turn on “Let phones connect to this server”. A QR code appears. It works once and expires after ten minutes; the page replaces it when it does.
3. On the phone, open Captae, tap the device menu at the top left › Manage Devices › Add Server, and scan the code. If scanning isn't possible, save a screenshot of the code to the phone's photo library and tap “Choose from Photos” on the scan screen.
4. Once paired, the server sits next to your home computers in the phone's device menu and is reachable from anywhere.

Things to know:

- The phone receives a token of its own, kept in the phone's keychain (iPhone) or Keystore (Android). It can add downloads, pause and resume them, browse the library, play, save to the phone and export by an edit plan. It cannot change settings, delete items or read site sign-ins.
- Paired phones are listed under Settings › Phones and can be removed at any time. Turning the switch off keeps every phone out (pairings stay, and work again once you turn it back on).
- The server's certificate must be one the phone already trusts (Let's Encrypt, Cloudflare and Tailscale all are). With your own certificate authority: on iPhone, install its root certificate and turn on full trust first. The Android app ignores root certificates you install yourself and only accepts the ones built into the system, so on Android the certificate has to be a publicly issued one.
- Changed the domain? Show a new QR code on the web page at the new address and scan it again. It stays the same device on the phone; no duplicate appears.
- After `CAPTAE_RESET_LOGIN=all`, paired phones are cleared along with everything else and need pairing again.
- Deployed on Cloudflare (billed by running time): while Captae is in the foreground on a phone it stays connected, so the instance doesn't sleep. It disconnects when the app goes to the background or the phone locks.
- With files in object storage, playback and saving to the phone fetch data straight from object storage (the server hands out a time-limited address), so `CAPTAE_S3_PUBLIC_ENDPOINT` (or `CAPTAE_S3_ENDPOINT` when unset) must be https as well.
