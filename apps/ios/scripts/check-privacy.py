#!/usr/bin/env python3
"""核对编好的 App 里每个包的隐私清单（PrivacyInfo.xcprivacy）和程序文件实际引用的接口对不对得上。

用法：python3 apps/ios/scripts/check-privacy.py <Captae.app 的路径>
  例：归档以后 …/Captae.xcarchive/Products/Applications/Captae.app

Apple 的规矩（https://developer.apple.com/documentation/bundleresources/describing-use-of-required-reason-api ）：
App 里每个用了「要说明理由的接口」的程序文件或动态库，装它的那个包（App、框架、扩展）里都要有一份隐私清单把这一类报上。
这个脚本对 App 本体、Frameworks/ 下的框架、PlugIns/ 下的扩展各做一遍：
  1. 用 nm 看程序文件引用了哪几类（C 函数按符号名，UserDefaults 按 Objective-C 的类）
  2. 读那个包里的清单报了哪几类
  3. 用了没报的算错（退出码 1）；报了没用的只提醒

查不到的：Swift / Objective-C 里按属性名用的那几样（`creationDate`、`volumeAvailableCapacityKey`、`systemUptime`、`activeInputModes`）
编出来以后只剩字符串常量和消息名，这里按能搜到的常量名、消息名粗查一遍，查到了当成「用了」。新写代码用到这几样时自己记得加。
只有 Debug 包才有的 *.debug.dylib 也算进去（Debug 包里有读启动参数的调试开关，会多出 UserDefaults）。
"""
import pathlib
import plistlib
import re
import subprocess
import sys

# 类别 → 认得出的符号（Apple 的名单：…/app-privacy-configuration/nsprivacyaccessedapitypes/nsprivacyaccessedapitype）
CATEGORIES = {
    "NSPrivacyAccessedAPICategoryFileTimestamp": [
        r"_stat(\$INODE64)?", r"_fstat(\$INODE64)?", r"_lstat(\$INODE64)?", r"_fstatat(\$INODE64)?",
        r"_getattrlistbulk", r"_NSURLCreationDateKey", r"_NSURLContentModificationDateKey",
        r"_NSFileCreationDate", r"_NSFileModificationDate",
    ],
    "NSPrivacyAccessedAPICategoryDiskSpace": [
        r"_statfs(\$INODE64)?", r"_fstatfs(\$INODE64)?", r"_statvfs", r"_fstatvfs",
        r"_NSURLVolumeAvailableCapacity\w*Key", r"_NSURLVolumeTotalCapacityKey", r"_NSFileSystemFreeSize", r"_NSFileSystemSize",
    ],
    "NSPrivacyAccessedAPICategorySystemBootTime": [r"_mach_absolute_time"],
    "NSPrivacyAccessedAPICategoryUserDefaults": [r"_OBJC_CLASS_\$_NSUserDefaults"],
    "NSPrivacyAccessedAPICategoryActiveKeyboards": [],
}
# 两类都算的（文件时间和磁盘空间的名单里都有）
BOTH = [r"_getattrlist", r"_fgetattrlist", r"_getattrlistat"]
# 只剩消息名的那几样
SELECTORS = {
    "NSPrivacyAccessedAPICategorySystemBootTime": ["systemUptime"],
    "NSPrivacyAccessedAPICategoryActiveKeyboards": ["activeInputModes"],
}


def undefined_symbols(binary: pathlib.Path) -> set[str]:
    out = subprocess.run(["nm", "-u", str(binary)], capture_output=True, text=True).stdout
    return {line.strip() for line in out.splitlines() if line.strip()}


def selectors(binary: pathlib.Path) -> str:
    return subprocess.run(["strings", "-a", str(binary)], capture_output=True, text=True, errors="replace").stdout


def used(bundle: pathlib.Path, name: str) -> dict[str, list[str]]:
    found: dict[str, list[str]] = {}
    binaries = [bundle / name] + sorted(bundle.glob("*.debug.dylib"))
    for binary in binaries:
        if not binary.is_file():
            continue
        symbols = undefined_symbols(binary)
        text = selectors(binary)
        for category, patterns in CATEGORIES.items():
            for pattern in patterns:
                hits = sorted(s for s in symbols if re.fullmatch(pattern, s))
                if hits:
                    found.setdefault(category, []).extend(hits)
        for pattern in BOTH:
            hits = sorted(s for s in symbols if re.fullmatch(pattern, s))
            for category in ("NSPrivacyAccessedAPICategoryFileTimestamp", "NSPrivacyAccessedAPICategoryDiskSpace"):
                if hits:
                    found.setdefault(category, []).extend(hits)
        for category, names in SELECTORS.items():
            for n in names:
                if re.search(rf"(?m)^{n}$", text):
                    found.setdefault(category, []).append(n)
    return {k: sorted(set(v)) for k, v in found.items()}


def declared(bundle: pathlib.Path) -> dict[str, list[str]] | None:
    manifest = bundle / "PrivacyInfo.xcprivacy"
    if not manifest.is_file():
        return None
    data = plistlib.loads(manifest.read_bytes())
    extra = set(data) - {"NSPrivacyTracking", "NSPrivacyTrackingDomains", "NSPrivacyCollectedDataTypes", "NSPrivacyAccessedAPITypes"}
    if extra:
        raise SystemExit(f"{manifest}: 清单里有不认识的键 {sorted(extra)}（App Store Connect 会退回）")
    return {e["NSPrivacyAccessedAPIType"]: e.get("NSPrivacyAccessedAPITypeReasons", []) for e in data.get("NSPrivacyAccessedAPITypes", [])}


def main() -> int:
    if len(sys.argv) != 2:
        print(__doc__)
        return 2
    app = pathlib.Path(sys.argv[1])
    bundles = [(app, app.stem)]
    bundles += [(p, p.stem) for p in sorted((app / "Frameworks").glob("*.framework"))]
    bundles += [(p, p.stem) for p in sorted((app / "PlugIns").glob("*.appex"))]
    bad = 0
    for bundle, name in bundles:
        use = used(bundle, name)
        decl = declared(bundle)
        print(f"== {bundle.name}")
        print("   清单：" + ("没有" if decl is None else "、".join(f"{k.removeprefix('NSPrivacyAccessedAPICategory')}{v}" for k, v in decl.items()) or "有，没报接口"))
        for category, hits in use.items():
            short = category.removeprefix("NSPrivacyAccessedAPICategory")
            ok = decl is not None and category in decl and decl[category]
            print(f"   {'✓' if ok else '✗ 用了没报'} {short}：{' '.join(hits)}")
            bad += 0 if ok else 1
        for category in (decl or {}):
            if category not in use:
                print(f"   · 报了但程序文件里没查到：{category.removeprefix('NSPrivacyAccessedAPICategory')}（不算错，核对一下是不是还用着）")
        if not use:
            print("   没用到要说明理由的接口")
    print("有用了没报的，见上" if bad else "都对得上")
    return 1 if bad else 0


if __name__ == "__main__":
    sys.exit(main())
