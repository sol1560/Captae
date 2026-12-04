# Captae

[简体中文](README.md) | English

<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>
<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily?language=Rust" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>

A local media downloader and manager for macOS, Windows and Linux. Paste a link, or click “Download” next to a video in your browser: Captae picks the quality, downloads it, saves it as a file that's easy to use, and adds it to a library you can search by subtitles.
AI assistants such as Claude and Cursor can also have it download, find items and transcribe through MCP. All files, items and sign-ins stay on your own computer. Open source under AGPL-3.0.

![Downloads](screenshots/downloads.png)

## What it does

- **Download**: video and audio from YouTube, Bilibili, X, Douyin / TikTok, Instagram and other sites (web pages go to yt-dlp), M3U8 (HLS) streams and direct media links.
  See how big each quality is before you download; pick what you want from playlists, multi-video posts and Bilibili parts; download only part of a video (“+” › “Download only part…” in the input box); for a stream that's live, “Record from now”, then “Stop and save” when you have enough.
- **Sites that need sign-in work too**: sign in once in Captae's own sign-in window, or let the browser extension bring along your browser's sign-in (see “Signing in” below).
- **Says why a download failed**: needs sign-in, needs verification, region-locked, blocked by the network, video removed, DRM-protected… Each case has its own explanation and a button for the next step, not a generic “failed”.
- **Library**: downloads are added automatically; search by title, tag and what's said in the subtitles. When a search matches a line in the subtitles, Captae shows which line and when: click it to play from there, cut out that line, or join several lines into one clip. Convert formats (MP4, WebM, MOV, ProRes, MP3, FLAC…), trim precisely, combine, swap audio tracks, generate and burn in subtitles (after translating, you can keep the original too for bilingual subtitles), Show in Finder. Re-encoding uses the graphics card, and falls back to regular encoding if it can't.
  Drag videos, audio and images (or folders of them) from your computer into the window to add them to the Library; the files stay where they are. “Copy files” lets you paste them into Finder or a video editor.
  You can have your own AI model (DeepSeek, OpenAI, a local Ollama…, with your own key) sort items into categories by content and tag them. Rename or merge the categories as you like, and new downloads are filed automatically. Only titles, descriptions and sources are sent, plus the thumbnail and the first part of the subtitles (up to 300 characters) when the text says too little.
- **Speech to text**: videos without subtitles are transcribed on your computer into subtitles and a transcript (faster-whisper; audio is never uploaded).
- **Send to AI**: turns a video into a transcript plus key frames on your clipboard. Paste it into an AI chat and the AI can understand the video.
- **Copy a link, then download**: if you copy a video link and open Captae within a minute, it asks on the Downloads page whether to download it (nothing pops up at the moment you copy). You can also paste straight into Captae. Text copied with “Share” in apps like Douyin, Xiaohongshu and Bilibili works too: Captae takes the link out of it. Paste several links at once and press Return to download them all. On macOS and Linux you can also drag a link from the browser's address bar into Captae to download it (on Windows, paste it).
- **Subscriptions**: subscribe to YouTube and Bilibili channels and playlists, or podcast RSS feeds. While Captae is open it checks every 6 hours, and the number of new videos shows next to “Subscriptions” in the sidebar. You can just be told, or have new videos downloaded automatically. When you paste a channel or playlist link, you can subscribe right there.
- **Browser extension**: a download button and a quality menu appear next to videos on web pages, with progress in the bottom-right corner. The toolbar panel lists the videos, audio and images you can download from the page, and recent finds also show up in Captae's sidebar.
  On YouTube, X, RedNote, Bilibili, TikTok, Douyin, Instagram and Facebook, the “Download” button sits right in the site's own row of buttons (next to Like and Share), and in a feed each post's button downloads that post's video.
  RedNote image posts and X image posts download as original images. You can also paste a RedNote image note (sign in to RedNote in Captae first) or a Douyin image post into Captae, and Live Photos are saved as Apple Live Photos. For videos with subtitles, you can download just the subtitles (SRT) from the menu.
- **Save web pages**: right-click a page and choose “Save this page”, or use Save › Save as web page in the extension panel. The whole page becomes one .html file with its images, fonts, styles and the current frame of each video inside, so it opens even offline. When Captae is open, it goes into the Library.
- **Clone sites**: right-click and choose “Clone site…” to record every request a page makes (optionally with up to 30 linked pages on the same site) into the Library. Later, Captae replays it on your computer with the site's own scripts still running, so you can click around and move between pages, even offline.
- **Rebuild with AI as an editable project**: if [magpie](https://github.com/yetone/magpie) is installed, a model you pick in magpie can rewrite a cloned page as a clean HTML / CSS project. Captae compares it with the original by screenshot and has it revised if it's far off (up to 3 rounds). This uses your model quota in magpie.
- **AI assistants**: the MCP server offers tools for downloading, converting, subtitles, trimming, combining, searching and filing the library, searching what's said in subtitles, presets, Send to AI and more. It also has a few prompts for studying a video (shots, structure, key points and quotes, moments to clip) that your own AI runs. You can turn it off entirely or allow only some tools, and every call is logged.
- **Languages**: the interface, messages and command line support 简体中文, English, 繁體中文, 日本語, 한국어, Deutsch, Español and Français. It follows your system by default and can be changed in Settings.

| | |
|---|---|
| ![Library](screenshots/library.jpg) | ![Welcome tour](screenshots/onboarding.jpg) |
| ![Settings: Signed-in sites](screenshots/settings.png) | ![AI assistant](screenshots/agent.png) |

## Downloading only part of a video

- In the input box on the Downloads page, click “+” › “Download only part…” and enter the start and end times (`1:23` or seconds; leave the end empty to go to the end). By default it cuts quickly at keyframes, so the part may start a little early; turn on “Precise cut” for a frame-accurate cut, which re-encodes and takes longer.
- Videos on web pages (YouTube, Bilibili and so on) download just that part, without downloading the whole video. Direct links and M3U8 can't be downloaded in part: they're downloaded whole, then cut, and only the part is kept. The file name and the title in the Library end with the time range.
- A part doesn't count as having “already downloaded” the video: the extension's download button stays as it was, and “Send to AI” won't use the part as the whole video.
- AI assistants: `start`, `end` and `precise` on `download`. Command line: `captae download <url> --section 1:23-4:56 [--precise]`.
- For a video that's already downloaded, use “Trim” in the Library.

## Recording live streams

- When Captae reads a link that's live right now (radio streams included), it says “This is a live stream in progress”, and recording starts only when you click “Record from now”. While recording, you can click “Stop and save” on the Downloads page, on the extension's card on the web page, or in the extension's toolbar panel;
  what was recorded becomes a playable file in your library. “Cancel recording” deletes what was recorded and asks you to confirm first. If the stream ends on its own, the recording is saved automatically.
- A live link you've recorded doesn't count as “already downloaded”: a live channel's link gives different content each time, so the extension's button, quality menu and toolbar panel never say “Downloaded” for it.
- When an AI assistant asks Captae to record a live stream, it records at most 10 minutes by default (the assistant can ask for a length, up to 180 minutes), then stops and saves automatically. You can also “Stop and save” in Captae any time sooner.
- Command line: `captae download <url> --record-live [--max-minutes N]`. Without `--max-minutes` it keeps recording; press Ctrl-C once to stop and save, and again to quit right away.
  Raw data that hasn't been processed yet is kept: the command line tells you where, and it's deleted automatically after 7 days.
- If Captae quits in the middle of a recording, it processes what was recorded into your library the next time it opens, and tells you once where it is.

## Connect an AI assistant

On Captae's “AI assistant” page:

- **Claude Desktop, Cursor**: click “Add automatically”. It first shows you which config file it will change and what it will add, and writes only after you confirm. Restart the AI assistant afterward.
- **Claude Code**: run the line shown on the page in a terminal; it looks like `claude mcp add captae -- /Applications/Captae.app/Contents/MacOS/captae mcp --stdio`.
- **Other AI assistants that support MCP**: the MCP command is `<Captae's location>/Contents/MacOS/captae mcp --stdio` (`captae.exe` in the install folder on Windows, `/usr/lib/Captae/captae` on Linux; stdio transport). If the assistant supports Skills, click “Export Skill file” and put the file in its skills folder (same content as `skills/captae/SKILL.md`).

On that page you can turn off AI access entirely or turn off individual tools. Only with Advanced mode on can the AI pass its own yt-dlp, aria2 and ffmpeg arguments. AI assistants can't see your sign-ins (cookies); when one asks Captae to download, the sites you've signed in to in Captae are used, just as when you download yourself. Everything it does is listed in “Recent calls”.

## What's supported

- Web videos go through the bundled [yt-dlp](https://github.com/yt-dlp/yt-dlp) (included in the installer and checked for updates every day), which covers over a thousand sites. After a site changes, yt-dlp may not be able to read it for a while;
  Captae then says “The download engine can't read this site right now” and points you to downloading it on the web page with the browser extension (the extension takes the address of the media playing on the page).
- Sites yt-dlp doesn't support, and image posts (Flickr, pixiv…), also go to the extension. RedNote image notes and Douyin image posts can also be pasted into Captae.
- **WeChat Channels**: share links (`weixin.qq.com/sph/…`) can be downloaded in the quality used for share previews (usually 720p), not the original. They're read through the Tencent Yuanbao account you sign in to in Captae. Yuanbao accounts have been banned for this before, so use one you don't rely on; Captae explains this before your first download. The videos are encrypted and are decrypted on your computer. Links to the Channels web version don't work.
- **No DRM**: for content protected by digital rights management, such as Netflix, Disney+, Spotify, Apple Music and VIP content on video sites, Captae says right away that it can't be downloaded and never tries to get around the protection. When members-only content only gives a preview clip without sign-in, that also counts as failed and isn't added to the library.
- No automatic CAPTCHA solving or filling: when a site asks for verification, Captae opens the page so you can complete it yourself.

**Only download content you have the right to download, and follow the site's terms of service and the laws where you live.** Captae is a tool; how you use it is your responsibility.

## Download

Get the latest version from [Releases](https://github.com/sol1560/Captae/releases/latest): the `.dmg` for macOS 12.3 or later (Apple Silicon), the `-setup.exe` for Windows 10 / 11 (x64), and the `.deb` and `.AppImage` for Linux (x86_64).
The same page lists the SHA256 of each file and has the source archives of the bundled GPL programs (FFmpeg, aria2, yt-dlp).

The interface comes in 8 languages (简体中文, English, 繁體中文, 日本語, 한국어, Deutsch, Español, Français). Everything other than Simplified Chinese was translated by AI and hasn't been reviewed by native speakers yet.
If something reads awkwardly, Issues and PRs are welcome (how to write translations: `docs/I18N.md`, in Chinese).

## Install (macOS, Apple Silicon)

1. Open `Captae_<version>_aarch64.dmg` and drag Captae into Applications.
2. The app is signed with an Apple Developer ID certificate and notarized by Apple. The first time you open it, macOS asks whether you're sure you want to open an app downloaded from the internet; click “Open”.
   Packages you build from source yourself aren't notarized (see “Development” below), so macOS blocks them the first time: go to System Settings › Privacy & Security and click “Open Anyway” at the bottom.
3. yt-dlp, deno, ffmpeg and aria2, used for downloading, converting and speeding up downloads, are all included. There's nothing else to install.
4. The first time you use speech to text, click “Download” in the Welcome tour or in Settings (this installs about 60 MB of components and a recognition model of about 480 MB into Captae's data folder).
5. Upgrading: just replace Captae in Applications. Your library, tags, settings and unfinished downloads are kept. If you later go back to an older version, the library still works,
   but once you change settings in the older version, the few settings that only exist in the newer one (update the download engine automatically, proxy, also use sign-ins from your browser) go back to their defaults;
   and when the older version's command line or AI assistant downloads something, unfinished downloads may disappear from the list on the Downloads page (the partly downloaded files are still there).

## Install (Windows 10 / 11, x64)

1. Run `Captae_<version>_x64-setup.exe`. It installs for the current user (in `%LOCALAPPDATA%\Captae` by default) and doesn't need administrator rights. If WebView2 isn't on your computer, the installer downloads it automatically.
2. This version of the installer isn't code-signed, so Windows shows “Windows protected your PC”: click “More info”, then “Run anyway”.
3. yt-dlp, deno, ffmpeg and aria2 are all included. Data is stored in `%LOCALAPPDATA%\Captae\data`, and downloads go to Videos › Captae by default.
4. Uninstalling: uninstall Captae in Settings › Apps. Your data (library, settings, sign-ins) is kept by default; check “Delete the application data” to remove it too. Downloaded videos are never deleted.
5. On Windows, “Also use sign-ins from your browser” can only read Firefox: Chrome, Edge and others encrypt sign-in data in a way only they can unlock. For sites that need sign-in, sign in inside Captae or let the browser extension bring your sign-in along.

## Install (Linux, x86_64)

- **deb** (Ubuntu 22.04 or later, Debian 12): `sudo apt install ./Captae_<version>_amd64.deb` (this also installs the GStreamer components needed to play video). The program is in `/usr/lib/Captae/`, and Captae appears in your app menu.
- **AppImage** (other distributions, glibc 2.35 or later): `chmod +x Captae_<version>_amd64.AppImage`, then run it.
- Data is stored in `~/.local/share/captae`, and downloads go to Videos › Captae (your XDG videos folder) by default.
- Reading sign-ins from Chrome-based browsers needs the system keyring (GNOME Keyring / KWallet) to be unlocked. Flatpak and Snap browsers can't be read.

## Updates

- From 0.3.0, Captae updates itself: once a day it asks GitHub whether there's a new version (it only checks the version number and sends no personal information). When there is one, it downloads it in the background and checks its signature,
  and “Update to x.y.z” appears in the sidebar. Click “Relaunch” to switch to the new version; if you don't, it's installed the next time you quit Captae. In Settings › About Captae you can check for updates by hand or turn off “Update Captae automatically” (it still checks every day, but you click “Download and update” yourself).
- **0.2.0 doesn't update itself**: download and install 0.3.0 or later once from [Releases](https://github.com/sol1560/Captae/releases/latest), and in-app updates work from then on.
- macOS: drag Captae into Applications and open it from there (a copy opened straight from the disk image can't update itself). Accounts that aren't administrators are asked for an administrator password when updating.
- Windows: updating runs the new installer, which only shows a progress bar and opens Captae when it's done.
- Linux: the deb version asks for your password (`pkexec`) when you click “Relaunch”, so it isn't installed automatically when you quit; the AppImage version replaces the `.AppImage` file itself (its folder needs to be writable).
- The browser extension follows along: after Captae updates, the extension reloads itself from the extension folder once. If you installed it from a different folder, the toolbar panel tells you; click “Reload” on the extensions page.

## Install the browser extension

On macOS, 16 browsers are supported: Chrome (including Beta, Dev, Canary and Chrome for Testing), Chromium, Edge (including Beta, Dev and Canary), Brave, Vivaldi, Opera, Opera GX, Arc and Aside.
On Windows: Chrome, Chromium, all Edge channels, Brave, Vivaldi, Opera, Opera GX and Arc. On Linux: Chrome, Chromium, Edge, Brave, Vivaldi and Opera (Flatpak versions need their sandbox loosened once, as the “Browser extension” page explains; the Snap version of Chromium usually can't connect). Firefox and Safari aren't supported.
The extension isn't in the stores yet, so load it in developer mode:

1. Open Captae, go to the “Browser extension” page in the sidebar (or page 2 of the Welcome tour), choose your browser and click “Install”. This opens that browser's extensions page and shows the extension folder in Finder (File Explorer on Windows, your file manager on Linux).
2. Turn on “Developer mode” in the top-right corner of the extensions page.
3. Click “Load unpacked” and choose the extension folder (`Captae.app/Contents/Resources/extension` on macOS, `extension` in the install folder on Windows, `/usr/lib/Captae/extension` for the Linux deb and `~/.local/share/captae/extension` for the AppImage; you can copy the location on the “Browser extension” page).
4. Back in Captae, once you see “Connected”, you're done. Each time Captae starts, it registers the connector the extension needs with the browsers you have installed, so there's nothing to set up by hand.

## Signing in to sites that need it

- **Sign in inside Captae**: when a download says it needs sign-in, click “Sign in to X” to open a separate sign-in window (the page is the site's own sign-in page, and the toolbar above it shows which site you're entering your password on).
  Once you're signed in, the window closes and the waiting download continues. You can also sign in and out in Settings › Signed-in sites. Verification works the same way: complete it in the window, then click “Done”.
- **Sign in with your browser**: passkeys don't work in the sign-in window, and clicking the password field won't offer your saved passwords (macOS only opens these up to browsers). To use them, click “Sign in with browser” in the toolbar:
  Captae opens the site's sign-in page in the browser that has the extension. Sign in there, and the extension hands the sign-in back to Captae, the window closes and the download continues (the browser extension needs to be installed first).
- **Bring your browser's sign-in with the extension**: “Use my sign-in for this site” in the extension panel is on by default (remembered per site), so sites you've signed in to in your browser just work when you download with the extension.
- **Read sign-ins from your browser**: “Also use sign-ins from your browser” in Settings is off by default. Turn it on and pasted links also use your browser's sign-ins (reading Chrome brings up a Keychain prompt; reading Safari needs Full Disk Access for Captae).
- YouTube is the exception: by default no sign-in is used, only for age-restricted videos, members-only videos, or when YouTube asks you to confirm you're not a bot (downloading a lot with an account may get the account limited by YouTube). You'll see a note the first time.
- Sign-ins stay on this computer: sign-ins made in Captae are kept in the sign-in window's own storage, written temporarily for the download engine during a download and deleted afterward; sign-ins brought along by the extension are used only for that one download.

## Self-hosting the web version

Captae also runs on your own NAS, VPS or a cloud platform, opened in a browser: downloads are stored on the server, and you watch, trim and convert them in the browser with the same interface as the desktop app. It has one owner and signs in with passkeys.

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/compose.yaml
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE     # the claim code, asked for when you first open http://localhost:8787
```

Images are published for amd64 and arm64. Setting up https (reverse proxy, Cloudflare Tunnel, Tailscale), deploying on Railway, the `full` image with speech to text and visual search,
updating and backing up, and what to watch out for on the public internet are all covered in the [deployment guide](docs/DEPLOY.en.md).

## Development

You need Rust and Node; the end-to-end tests also need ffmpeg, aria2c and yt-dlp on your machine (`brew install ffmpeg aria2 yt-dlp`).

```
cd apps/desktop && npm ci                         # UI dependencies (first time only)
cargo test -p captae-core                         # core library unit tests + end-to-end tests
cargo test -p captae-desktop                      # desktop command allowlist, sign-in window rules, routing
cd apps/desktop && npx tsc --noEmit -p .          # UI type check
cd apps/desktop && npm run build:mock             # demo build: open dist-mock/index.html?mock in a browser to see every screen without a backend
cd apps/desktop && npm run build:popup            # build the extension's toolbar panel into extension/popup/
cargo run -p captae-cli -- mcp --stdio            # MCP server
```

Build the development desktop app with a different identifier and run it with a test data folder; otherwise it gets handed off to the Captae you're using and reads and writes your real data:

```
TAURI_CONFIG='{"identifier":"app.captae.dev"}' cargo build -p captae-desktop
CAPTAE_HOME=<test folder> target/debug/captae-desktop
```

When testing on a computer someone else is using, run the test build with its window hidden and quit it normally when you're done (don't `kill -9` it). How to do that, and the debug switches, are in section 11 of `docs/DESIGN.md`.

To load the extension during development: turn on Developer mode at `chrome://extensions` and load `extension/` from the repository.

Packaging:

```
cargo install tauri-cli --version "^2" --locked   # only once
scripts/build-release.sh                          # prepares the bundled programs, builds the dmg and checks it; strips local paths at build time (the app doesn't contain the packager's user name); building the dmg needs Python 3.11 or later, and building the bundled aria2 from source needs pkg-config
                                                  # signs automatically and submits to Apple for notarization when a Developer ID certificate is in the keychain and notarization credentials are set up (see section 12 of docs/DESIGN.md)
```

More, all in Chinese: handoff notes `HANDOFF.md` (current state, testing status, what's not done yet), design and architecture `docs/DESIGN.md`, UI guidelines `docs/design/README.md`, motion guidelines `docs/MOTION.md`, localization `docs/I18N.md`,
licensing and business model `docs/LICENSING.md`. Instructions for AI assistants are in English: `skills/captae/SKILL.md`.

## License

Captae's own code is licensed under AGPL-3.0-or-later (`LICENSE`). The yt-dlp, FFmpeg and aria2 bundled in the installer are standalone programs that keep their own licenses (including GPL).
Open-source components, fonts and images used in the interface are listed in `THIRD_PARTY_NOTICES.md` and `licenses/`.

## Sponsor

<a href="https://volae.net"><img src="docs/sponsors/volae.png" alt="Volae" height="64"></a>

Thanks to **[Volae](https://volae.net)** for sponsoring Captae.

Volae is a customer relationship and growth system for businesses that sell to companies or to individuals. Your customers are scattered across email, chat, social and outreach; Volae merges each person into one record
(where they came from, what they asked, what they bought, grouped by company for B2B) and hands it to an always-on Coworker that runs the missions you set to win and keep customers. Only the calls that need your judgment land in “Waiting for you”.

- **SEO and GEO**: asks ChatGPT, Perplexity, Gemini and other AI engines the questions real buyers ask, to see whether they mention you, what they say about you and whom they cite. When they get something wrong, it drafts the change to your site for your approval, then asks again after it ships to check that the answer changed.
- **Social**: finds discussions about you across 14 platforms, writes replies and rehearses them first, and posts only after you say yes.
- **B2B prospecting**: finds the right companies and local shops, shows you a few sample emails first, then sends first emails and follow-ups in the style you approved.
- **Customers**: answers your inbox, tracks customer health and writes check-in emails. Questions that keep coming up in support become topics for content and outreach.
- **Getting started**: paste your URL. Your Coworker reads your site, asks up to 4 quick questions, shares its take on your product, buyers and competitors, and drafts your first plan. No forms to fill in or accounts to connect first.
- Use it on the web or from your own Claude Code / Codex. Every plan has every feature and differs only in credits; start free with 200 credits when you add a card (adding a card doesn't charge it).

## Friends

- [LINUX DO](https://linux.do): a Chinese-language tech community about development, AI, open-source software and handy tools.


<picture>
  <source media="(prefers-color-scheme: dark)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date&theme=dark" />
  <source media="(prefers-color-scheme: light)" srcset="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
  <img alt="Star History Chart" src="https://api.star-history.com/svg?repos=sol1560/Captae&type=Date" />
</picture>
