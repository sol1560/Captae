# Captae

[Home](README.md) | [简体中文](README.zh-CN.md) | English

<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>
<a href="https://trendshift.io/repositories/382919?utm_source=trendshift-badge&amp;utm_medium=badge&amp;utm_campaign=badge-trendshift-382919" target="_blank" rel="noopener noreferrer"><img src="https://trendshift.io/api/badge/trendshift/repositories/382919/daily?language=Rust" alt="sol1560%2FCaptae | Trendshift" width="250" height="55"/></a>

A local media downloader and manager for macOS, Windows and Linux. Paste a link, or click “Download” next to a video in your browser: Captae picks the quality, downloads it, saves it as a file that's easy to use, and adds it to a library you can search by subtitles.
AI assistants such as Claude and Cursor can also have it download, find items and transcribe through MCP. All files, items and sign-ins stay on your own computer. From 1.0 you can also deploy Captae on your own server and open it in a browser, and then they stay on that server. Open source under AGPL-3.0.

![Downloads](screenshots/downloads.en.png)

## What it does

- **Download**: video and audio from YouTube, Bilibili, X, Douyin / TikTok, Instagram, Threads and other sites (most web pages go to yt-dlp; Captae reads Threads post links itself), M3U8 (HLS) streams and direct media links.
  See how big each quality is before you download, and on sites like YouTube choose the exact quality, format and codec yourself (listed with bitrate and size); pick what you want from playlists, collections (Bilibili, Douyin), multi-video posts and Bilibili parts, and when a video belongs to a collection, “Download the whole collection” right from it; download only part of a video (“+” › “Download only part…” in the input box); remove sponsor segments from YouTube videos; for a stream that's live, “Record from now”, then “Stop and save” when you have enough.
- **Sites that need sign-in work too**: sign in once in Captae's own sign-in window, or let the browser extension bring along your browser's sign-in (see “Signing in” below).
- **Says why a download failed**: needs sign-in, needs verification, region-locked, blocked by the network, video removed, DRM-protected… Each case has its own explanation and a button for the next step, not a generic “failed”.
- **Library**: downloads are added automatically; search by title, tag, what's said in the subtitles and what's in the picture (see “Search” below). When a search matches a line in the subtitles, Captae shows which line and when: click it to play from there, cut out that line, or join several lines into one clip. Convert formats (MP4, WebM, MOV, ProRes, MP3, FLAC…), trim precisely, combine, swap audio tracks, generate subtitles and put bilingual subtitles into the video (see “Bilingual subtitles” below), Show in Finder. Re-encoding uses the graphics card, and falls back to regular encoding if it can't.
  Drag videos, audio and images (or folders of them) from your computer into the window to add them to the Library; the files stay where they are. “Copy files” lets you paste them into Finder or a video editor.
  You can have your own AI model (DeepSeek, OpenAI, a local Ollama…, with your own key) sort items into categories by content and tag them. Rename or merge the categories as you like, and new downloads are filed automatically. Only titles, descriptions and sources are sent, plus the thumbnail and the first part of the subtitles (up to 300 characters) when the text says too little.
- **Preview and trimming** (1.0): watch items right in the Library, or click “Expand” to fill the page. Mark the parts you want to keep on the timeline, or delete lines in the subtitles, then export lossless or exact. The original file isn't touched (see “Preview and trimming” below).
- **Visual search** (1.0): describe a picture in a sentence to find it. The model runs on your own computer and no frames are uploaded (see “Search” below).
- **Add to Apple Music** (1.0, macOS): songs and music videos in the Library are tidied up and added to the Music app: the song is identified, the title, album and artwork filled in, lyrics included, and the extra intro and outro of a music video cut (see “Add to Apple Music” below).
- **Speech to text**: videos without subtitles are transcribed on your computer into subtitles and a transcript (faster-whisper; audio is never uploaded).
- **Send to AI**: turns a video into a transcript plus key frames on your clipboard. Paste it into an AI chat and the AI can understand the video.
- **Copy a link, then download**: if you copy a video link and open Captae within a minute, it asks on the Downloads page whether to download it (nothing pops up at the moment you copy). You can also paste straight into Captae. Text copied with “Share” in apps like Douyin, Xiaohongshu and Bilibili works too: Captae takes the link out of it. Paste several links at once and press Return to download them all. On macOS and Linux you can also drag a link from the browser's address bar into Captae to download it (on Windows, paste it).
- **Subscriptions**: subscribe to YouTube and Bilibili channels and playlists, or podcast RSS feeds. While Captae is open it checks every 6 hours, and the number of new videos shows up next to “Subscriptions” in the sidebar. You can just be told, or have new videos downloaded automatically. When you paste a channel or playlist link, you can subscribe right there.
- **Record streamers when they go live**: subscribe to Douyin and Bilibili live rooms. While Captae is open it checks every minute and starts recording as soon as the stream begins, no sign-in needed. If the stream drops, it picks up again; when it ends, the recording is saved to your library. You can also just be told, or keep only the audio. Nothing is recorded while Captae is closed or your computer is asleep.
- **Browser extension**: a download button and a quality menu appear next to videos on web pages, with progress in the bottom-right corner. The toolbar panel lists the videos, audio and images you can download from the page, and recent finds also show up in Captae's sidebar.
  On YouTube, X, RedNote, Bilibili, TikTok, Douyin, Instagram, Threads and Facebook, the “Download” button sits right in the site's own row of buttons (next to Like and Share), and in a feed each post's button downloads that post's video.
  Image posts on RedNote, X, Threads and Instagram download as original images (for Instagram, sign in to it in your browser; otherwise you only get the images shown on the page, which may be smaller). You can also paste a RedNote image note (sign in to RedNote in Captae first) or a Douyin or Threads image post into Captae, and Live Photos are saved as Apple Live Photos. For videos with subtitles, you can download just the subtitles (SRT) from the menu.
  From 1.0 the extension can also connect to a Captae server you host yourself and have the server do the downloading (see “Self-hosting the web version” below).
- **Save web pages**: right-click a page and choose “Save this page”, or use Save › Save as web page in the extension panel. The whole page becomes one .html file with its images, fonts, styles and the current frame of each video inside, so it opens even offline. When Captae is open, it goes into the Library.
- **Clone sites**: right-click and choose “Clone site…” to record every request a page makes (optionally with up to 30 linked pages on the same site) into the Library. Later, Captae replays it on your computer with the site's own scripts still running, so you can click around and move between pages, even offline.
- **Rebuild with AI as an editable project**: if [magpie](https://github.com/yetone/magpie) is installed, a model you pick in magpie can rewrite a cloned page as a clean HTML / CSS project. Captae compares it with the original by screenshot and has it revised if it's far off (up to 3 rounds). This uses your model quota in magpie.
- **AI assistants**: the MCP server offers tools for downloading, converting, subtitles, trimming, combining, searching and filing the library, searching what's said in subtitles, presets, Send to AI and more. It also has a few prompts for studying a video (shots, structure, key points and quotes, moments to clip) that your own AI runs. You can turn it off entirely or allow only some tools, and every call is logged.
- **Self-hosted web version** (1.0): put Captae on your own NAS, VPS or a cloud platform and open it in a browser, with the same interface as the desktop app (see “Self-hosting the web version” below).
- **Phones and iPad**: Captae for iPhone, iPad and Android is still in the works and will be released separately (see “Phones and iPad” below).
- **File names and info**: file names can include the creator, date, site, ID and quality, and files can go into folders by creator or site (Settings › Downloads › “File name”). When a multi-part Bilibili title is too long, the name of each episode is kept; you can also use the episode name only. Videos and audio are saved with their title, creator, date, thumbnail and chapters inside, so other players show them too; you can turn this off.
- **Languages**: the interface, messages and command line support 简体中文, English, 繁體中文, 日本語, 한국어, Deutsch, Español and Français. It follows your system by default and can be changed in Settings.
- **Dark appearance**: choose System (the default), Light or Dark in Settings › General › “Appearance”, on the desktop and in the web version.

| | |
|---|---|
| ![Library](screenshots/library.en.jpg) | ![Welcome tour](screenshots/onboarding.en.jpg) |
| ![Settings: Signed-in sites](screenshots/settings.en.png) | ![AI assistant](screenshots/agent.en.png) |

## Downloading only part of a video

- In the input box on the Downloads page, click “+” › “Download only part…” and enter the start and end times (`1:23` or seconds; leave the end empty to go to the end). By default it cuts quickly at keyframes, so the part may start a little early; turn on “Precise cut” for a frame-accurate cut, which re-encodes and takes longer.
- Videos on web pages (YouTube, Bilibili and so on) download just that part, without downloading the whole video. Direct links and M3U8 can't be downloaded in part: they're downloaded whole, then cut, and only the part is kept. The file name and the title in the Library end with the time range.
- A part doesn't count as having “already downloaded” the video: the extension's download button stays as it was, and “Send to AI” won't use the part as the whole video.
- AI assistants: `start`, `end` and `precise` on `download`. Command line: `captae download <url> --section 1:23-4:56 [--precise]`.
- For a video that's already downloaded, use “Trim” in the Library.

## Removing sponsor segments

- YouTube only. Turn on “Settings › Downloads › Remove sponsor segments from YouTube videos” to remove them from everything you download, and pick which kinds below it (sponsor ads, self-promotion, like and subscribe reminders, intros, outros, non-music parts of music videos). To change it for one download, paste the link and click “+” › “Remove sponsor segments” in the input box.
- The segments come from [SponsorBlock](https://sponsor.ajay.app), where viewers mark them (data provided under [CC BY-NC-SA 4.0](https://creativecommons.org/licenses/by-nc-sa/4.0/)). Videos nobody has marked are downloaded whole. The lookup sends only the first 4 characters of a hash of the video ID, so the service can't tell which video you're downloading.
- The cut happens after the download, without re-encoding, so the quality stays the same. It can only cut at keyframes, so a few seconds may remain at a cut, but none of the actual video is lost. Subtitles you later get from the site in the Library are shifted to match the cut video.
- Not applied together with “Download only part”. AI assistants: `skip_sponsors` on `download`. Command line: `captae download <url> --skip-sponsors`.

## Recording live streams

- When Captae reads a link that's live right now (radio streams included), it says “This is a live stream in progress”, and recording starts only when you click “Record from now”. While recording, you can click “Stop and save” on the Downloads page, on the extension's card on the web page, or in the extension's toolbar panel;
  what was recorded becomes a playable file in your library. “Cancel recording” deletes what was recorded and asks you to confirm first. If the stream ends on its own, the recording is saved automatically.
- A live link you've recorded doesn't count as “already downloaded”: a live channel's link gives different content each time, so the extension's button, quality menu and toolbar panel never say “Downloaded” for it.
- When an AI assistant asks Captae to record a live stream, it records at most 10 minutes by default (the assistant can ask for a length, up to 180 minutes), then stops and saves automatically. You can also “Stop and save” in Captae any time sooner.
- Command line: `captae download <url> --record-live [--max-minutes N]`. Without `--max-minutes` it keeps recording; press Ctrl-C once to stop and save, and again to quit right away.
  Raw data that hasn't been processed yet is kept: the command line tells you where, and it's deleted automatically after 7 days.
- If Captae quits in the middle of a recording, it processes what was recorded into your library the next time it opens, and tells you once where it is.

## Preview and trimming

New in 1.0.

- **Preview**: select an item in the Library and click the small preview on the right to play it. “Expand” next to it puts the picture on a full page with the subtitles line by line on the right; click a line to jump there.
  On macOS the player is now libmpv: MKV, WebM, AV1, 10-bit HEVC, multiple audio tracks and embedded subtitles, which couldn't be played before, all work, with playback speed, frame stepping, subtitle and audio track selection, volume, full screen, and saving a frame to the Library.
- **Trimming**: once expanded, switch from “Preview” to “Trim” at the top right. Drag on the timeline, or play to the spot you want and press `I` / `O`, to mark a part to keep. You can mark many parts; they're listed under “Clips” on the right.
  Export as “Lossless” (no re-encoding; each part starts at a keyframe, so it may start a little early) or “Exact” (frame-accurate, re-encodes), as “One file” or “Separate files”. Exports are new files, added to the Library under the original item; the original file isn't touched.
- **Cut by subtitles**: switch the right side to “By line”, select some lines and choose “Delete selected”, or “Keep only selected”, and the parts on the timeline follow. A little extra is kept before and after each kept line (0.3 seconds by default; you can change it). If there are no subtitles, generate them with “Speech to text” first.
- Marked parts and deleted lines are saved automatically (in the library) and are still there next time. ⌘Z / Ctrl+Z undoes, ⇧⌘Z redoes.
- Keys: Space to play and pause, `←` `→` to jump 5 seconds, `↑` `↓` for volume, `M` to mute, `,` `.` for the previous and next frame, `[` `]` for slower and faster, `S` to save a frame, `F` for full screen, `Esc` to go back to the Library, `?` for the full list.

Limits:

- **On Windows and Linux, this version still previews with the system's own playback** (no libmpv): the formats that play are the same as before, and files that can't play offer “Open with default app”. The same controls and trimming are there, without audio track switching or saving a frame, and frame stepping moves in steps of 1/30 second.
- When “Lossless” joins several parts into one file, there's a small hitch at each join (about 0.1 second extra, with the picture holding for two or three frames). Use “Exact” if it has to be frame-perfect.
- Cutting by subtitles works on whole lines, not single words. There's no picture-in-picture.
- On macOS, while you drag the window's edge to resize it, a gap of a few points can show briefly beside the picture; it lines up when you stop.

## Bilingual subtitles

Select an item in the Library, then on the right go to “Tools › Subtitles”:

- **Original**: “Site subtitles” downloads the site's own subtitles (YouTube, Bilibili and the like); if there are none, “Speech to text” recognizes them on this computer.
- **Translation**: turn on “Translate to English” (it follows the interface language), and under “Translation” choose the video's own subtitles in that language, YouTube auto-translate, or the AI model from Settings.
  A track from the site is lined up with the original by time, line by line. YouTube auto-translations sometimes can't be downloaded again for a few minutes; if an AI model is set up, Captae then translates with it instead.
  To set one up, go to “Settings › AI model”, choose a service (DeepSeek, OpenAI and so on) and add your own key; local Ollama and LM Studio don't need one. If “Model” is empty (Gemini, Ollama, LM Studio), type a model name too. This is separate from connecting an “AI assistant”.
- **Subtitles show** “Original + translation” makes them bilingual: two lines per subtitle, the translation on top and the original below in a smaller size.
- **Put subtitles in the video** (saves a new video, the original file isn't touched):
  - “Subtitle track”: no re-encoding, done in seconds. Turn them on or off and switch languages in the player's subtitle menu (QuickTime, iPhone, Apple TV, IINA and VLC all support it); there's a “translation + original” track and an original-only track. In MP4 the player decides how they look; MKV carries the look chosen below.
  - “Burned in”: drawn into the picture so they show up anywhere, but it re-encodes and takes longer. Looks: “Translucent box” (a translucent dark box behind the text) and “Soft glow” (no box, a soft dark glow around the letters).
- The AI assistant's `subtitle` tool can do it too: `translation_track` picks which of the site's tracks to use as the translation, `embed` is `track` or `burn`, and `burn_style` is `plate` or `glow`.

## Search

There's one search box at the top of the Library, and results come in three groups, most certain first:

- **Titles and tags**.
- **Said in subtitles**: which line and when; click to play from there. Two-character Chinese words find lines too (fixed in 1.0).
- **Similar-looking frames** (1.0): finds shots and images by what's in the picture. Just write a sentence (“a rocket launch”, “有猫的镜头”), in English or Chinese. Click a thumbnail to play from that moment.

Getting started with visual search:

1. Click “Download” in Settings › Search (you're also asked the first time you search). The model is Google's SigLIP 2, about 412 MB on macOS and about 785 MB on Windows and Linux, downloaded from Hugging Face into Captae's data folder.
2. After that, Captae goes through the videos and images in your library in the background while idle (one frame per shot, one more every 30 seconds in long shots, at most 480 frames per item). You can pause it. Only items it has gone through can be found; while the model isn't downloaded or indexing isn't finished, a status line sits where that group would be, and the other two groups work as usual.
3. The model runs only on your computer. Neither your frames nor what you search for is sent to any service.

Limits:

- That group is “similar”, not exact, and its heading always says “Matched by what's in the picture, may include misses”. On a small test set of our own (498 frames, 15 queries each in Chinese and English), a correct frame was in the top 5 for 100% of English queries and 87% of Chinese ones. Chinese queries let in more unrelated frames, and something that isn't in your library at all can still bring up a few loosely related ones.
- Once the model is downloaded, Captae checks it first. If this computer computes it wrong, it says “Visual search can't be used on this computer”, and titles and subtitles can still be searched.
- If you don't download the model, it takes up nothing. If you no longer want it, turn it off and delete the model in Settings › Search.
- AI assistants: `search_cues` searches what's said in subtitles and `search_frames` searches frames (download the model in Captae first).

## Add to Apple Music (macOS)

Right-click a song or a music video in the Library and choose “Add to Apple Music…” (the same button is in the details). Captae tidies it up and adds it to the “Captae” playlist in the Music app:

- **Identifying the song**: Shazam recognizes which song it is, and the title, artist, album, year, track number and artwork come from Apple's catalog; if it isn't recognized, Captae searches by the video title. You can change every field before adding, and swap the artwork for a frame from the video or a picture from your computer.
- **Lyrics**: looked up in the AMLL TTML lyrics database and LRCLIB, written into the song's info (Music shows plain-text lyrics), with timed lyrics saved as a TTML file next to the item. The video's own subtitles or lyrics you paste work too.
- **Extra intro and outro in music videos**: cut by default when you add audio only (using the timing Shazam gives); you can turn it off before adding.
- **Format**: audio only (.m4a) or a music video (.m4v); pick the default in Settings › Apple Music.
- **Timing lyrics on this Mac** (optional): when lyrics are text only, or their timing doesn't match this audio, speech recognition can time them on your Mac; installing “More accurate timing” (about a 2.1 GB download, needs Python 3.10–3.13) times Chinese songs much better.

Good to know:

- Only the macOS desktop app has this; there's no such entry on Windows, Linux, the web version or phones.
- The first time, macOS asks whether Captae may control Music; allow it. If it isn't allowed, the file goes into the “Automatically Add to Music” folder instead, and Music picks it up while it's open.
- What goes online: to identify a song, fingerprints of a few short clips (not the audio itself) are sent to Apple's Shazam (you can turn this off in Settings › Apple Music); album info and artwork come from Apple's iTunes Search API and composers from MusicBrainz (an ID, or the title and artist, is sent);
  lyrics come from the AMLL lyrics database on GitHub and from LRCLIB (an ID, or the title, artist, album and duration, is sent); the components for speech recognition and “More accurate timing” are downloaded from PyPI and Hugging Face, only after you click Download. All of these go through Captae's proxy settings.
- Not yet possible: changing a song that's already in Music (you can only “Edit and add again”), or adding from the browser extension, AI assistants or the command line.

## Connect an AI assistant

On Captae's “AI assistant” page:

- **Claude Desktop, Cursor**: click “Add automatically”. It first shows you which config file it will change and what it will add, and writes only after you confirm. Restart the AI assistant afterward.
- **Claude Code**: run the line shown on the page in a terminal; it looks like `claude mcp add captae -- /Applications/Captae.app/Contents/MacOS/captae mcp --stdio`.
- **Other AI assistants that support MCP**: the MCP command is `<Captae's location>/Contents/MacOS/captae mcp --stdio` (`captae.exe` in the install folder on Windows, `/usr/lib/Captae/captae` on Linux; stdio transport). If the assistant supports Skills, click “Export Skill file” and put the file in its skills folder (same content as `skills/captae/SKILL.md`).

On that page you can turn off AI access entirely or turn off individual tools. Only with Advanced mode on can the AI pass its own yt-dlp, aria2 and ffmpeg arguments. AI assistants can't see your sign-ins (cookies); when one asks Captae to download, the sites you've signed in to in Captae are used, just as when you download yourself. Everything it does is listed in “Recent calls”.

## What's supported

From 1.0, everything Captae downloads and processes with is called **Captae Engine**: Captae's own parsers for a few sites (Douyin, RedNote image notes, WeChat Channels, Bilibili parts), plus yt-dlp, FFmpeg, aria2 and deno, which are standalone open-source programs.
The Captae Engine card in Settings lists the version and license of each part and opens the full license texts. yt-dlp is checked for updates every day; Captae's own site parsers follow Captae's version.

- Most web videos go through the bundled [yt-dlp](https://github.com/yt-dlp/yt-dlp), which covers over a thousand sites. After a site changes, yt-dlp may not be able to read it for a while;
  Captae then says “Captae can't read this site right now (the site may have changed)” and points you to downloading it on the web page with the browser extension (the extension takes the address of the media playing on the page).
- **Douyin** is read by Captae itself. The desktop app reads it in a web page you don't see. From 1.0, the command line and AI assistants can read it too when the desktop app isn't open, using the bundled deno to run the signing script from Douyin's own web page. This follows how Douyin checks requests, so it may stop working for a while when Douyin changes.
- Sites yt-dlp doesn't support, and image posts (Flickr, pixiv…), also go to the extension. RedNote image notes and Douyin image posts can also be pasted into Captae.
- **WeChat Channels**: share links (`weixin.qq.com/sph/…`) can be downloaded in the quality used for share previews (usually 720p), not the original. They're read through the Tencent Yuanbao account you sign in to in Captae. Yuanbao accounts have been banned for this before, so use one you don't rely on; Captae explains this before your first download. The videos are encrypted and are decrypted on your computer. Links to the Channels web version don't work.
- **No DRM**: for content protected by digital rights management, such as Netflix, Disney+, Spotify, Apple Music and VIP content on video sites, Captae says right away that it can't be downloaded and never tries to get around the protection. When members-only content only gives a preview clip without sign-in, that also counts as failed and isn't added to the library.
- No automatic CAPTCHA solving or filling: when a site asks for verification, Captae opens the page so you can complete it yourself.

**Only download content you have the right to download, and follow the site's terms of service and the laws where you live.** Captae is a tool; how you use it is your responsibility.

## Download

Get the latest version from [Releases](https://github.com/sol1560/Captae/releases/latest): the `.dmg` for macOS 12.3 or later (`_aarch64.dmg` for Apple Silicon, `_x64.dmg` for Intel), the `-setup.exe` for Windows 10 / 11 (x64), and the `.deb` and `.AppImage` for Linux (x86_64).
The same page lists the SHA256 of each file and has the source archives of the bundled GPL programs (FFmpeg, aria2, yt-dlp, and from 1.0 mpv).
<!-- Release placeholder (README-1): once the 1.0 release is out, check this sentence: the source archives must include mpv 0.42.0 and the FFmpeg bundled with PyAV in the server's full image (see “1.0 发版的顺序” in HANDOFF). Then delete this comment. -->

The server image isn't on that page; see “Self-hosting the web version” below. The phone apps (iPhone, iPad, Android) are still in the works and will be released separately.
<!-- Release placeholder (README-2): once the phone apps are released, add how to get them here: the TestFlight / App Store link for iOS; for Android, which release has the APK, the SHA-256 fingerprint of the signing certificate, and the address and fingerprint of the F-Droid repository (which route to take hasn't been decided). -->

The interface comes in 8 languages (简体中文, English, 繁體中文, 日本語, 한국어, Deutsch, Español, Français). Everything other than Simplified Chinese was translated by AI and hasn't been reviewed by native speakers yet.
If something reads awkwardly, Issues and PRs are welcome (how to write translations: `docs/I18N.md`, in Chinese).

## Install (macOS, Apple Silicon)

1. Open `Captae_<version>_aarch64.dmg` (on Intel Macs, `_x64.dmg`, available since 1.1.0; no visual search, and re-encoding runs on the CPU) and drag Captae into Applications.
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
- With the interface in Chinese, Captae invites you once to its user groups (WeChat and QQ, both in Chinese); after that they're in Settings › About Captae. Before showing the QR codes it asks GitHub for the current ones, and sends no personal information.
- **0.2.0 doesn't update itself**: download and install 0.3.0 or later once from [Releases](https://github.com/sol1560/Captae/releases/latest), and in-app updates work from then on.
- macOS: drag Captae into Applications and open it from there (a copy opened straight from the disk image can't update itself). Accounts that aren't administrators are asked for an administrator password when updating.
- Windows: updating runs the new installer, which only shows a progress bar and opens Captae when it's done.
- Linux: the deb version asks for your password (`pkexec`) when you click “Relaunch”, so it isn't installed automatically when you quit; the AppImage version replaces the `.AppImage` file itself (its folder needs to be writable).
- The browser extension follows along: after Captae updates, the extension reloads itself from the extension folder once. If you installed it from a different folder, the toolbar panel tells you; click “Reload” on the extensions page.

## Install the browser extension

On macOS, 17 browsers are supported: Chrome (including Beta, Dev, Canary and Chrome for Testing), Chromium, Edge (including Beta, Dev and Canary), Brave, Vivaldi, Opera, Opera GX, Arc, Aside and 115Browser.
On Windows: Chrome, Chromium, all Edge channels, Brave, Vivaldi, Opera, Opera GX, Arc and 115Browser. On Linux: Chrome, Chromium, Edge, Brave, Vivaldi, Opera and 115Browser (Flatpak versions need their sandbox loosened once, as the “Browser extension” page explains; the Snap version of Chromium usually can't connect). Firefox and Safari aren't supported.
The extension isn't in the stores yet, so load it in developer mode:

1. Open Captae, go to the “Browser extension” page in the sidebar (or page 2 of the Welcome tour), choose your browser and click “Install”. This opens that browser's extensions page and shows the extension folder in Finder (File Explorer on Windows, your file manager on Linux).
2. Turn on “Developer mode” in the top-right corner of the extensions page.
3. Click “Load unpacked” and choose the extension folder (`Captae Extension` in Movies › Captae on macOS, `extension` in the install folder on Windows, `/usr/lib/Captae/extension` for the Linux deb and `~/.local/share/captae/extension` for the AppImage; you can copy the location on the “Browser extension” page). On macOS you can also drag the folder from Finder onto the extensions page.
4. Back in Captae, once you see “Connected”, you're done. Each time Captae starts, it registers the connector the extension needs with the browsers you have installed, so there's nothing to set up by hand.

## Signing in to sites that need it

- **Sign in inside Captae**: when a download says it needs sign-in, click “Sign in to X” to open a separate sign-in window (the page is the site's own sign-in page, and the toolbar above it shows which site you're entering your password on).
  Once you're signed in, the window closes and the waiting download continues. You can also sign in and out in Settings › Signed-in sites. Verification works the same way: complete it in the window, then click “Done”.
- **Sign in with your browser**: passkeys don't work in the sign-in window, and clicking the password field won't offer your saved passwords (macOS only opens these up to browsers). To use them, click “Sign in with browser” in the toolbar:
  Captae opens the site's sign-in page in the browser that has the extension. Sign in there, and the extension hands the sign-in back to Captae; the window closes and the download continues (the browser extension needs to be installed first).
- **Import cookies.txt** (1.0): in Settings › Signed-in sites, click “Import cookies.txt…” and choose a Netscape-format cookies.txt exported by a browser extension or yt-dlp.
  Only sites Captae knows are imported (YouTube, Bilibili, X, Douyin and so on). They're kept in the sign-in window's storage like sign-ins made in Captae, and you sign out of them in the same place.
- **Bring your browser's sign-in with the extension**: “Use my sign-in for this site” in the extension panel is on by default (remembered per site), so sites you've signed in to in your browser just work when you download with the extension.
- **Read sign-ins from your browser**: “Also use sign-ins from your browser” in Settings is off by default. Turn it on and pasted links also use your browser's sign-ins (reading Chrome brings up a Keychain prompt; reading Safari needs Full Disk Access for Captae).
- YouTube is the exception: by default no sign-in is used, except for age-restricted videos, members-only videos, or when YouTube asks you to confirm you're not a bot (downloading a lot with an account may get the account limited by YouTube). You'll see a note the first time.
- Sign-ins stay on this computer: sign-ins made in Captae are kept in the sign-in window's own storage, written temporarily for the download engine during a download and deleted afterward; sign-ins brought along by the extension are used only for that one download.

## Phones and iPad

Captae for iPhone, iPad and Android is still in the works. It wasn't released with 1.0 and will be released separately. For now there's no Phones section in the desktop app's or the web version's Settings, and pairing isn't available.

> The apps haven't been released on the App Store, TestFlight, GitHub Releases or F-Droid yet. The code is in the repository (`apps/ios`, `apps/android`) and you can build it from source (see “Development” below), but pairing with a computer or your own server will only work once the apps are released.

Until then, iPhone and iPad can use [Apple Shortcuts](apps/shortcuts/README.md) (in Chinese): save videos and picture posts from Douyin and Xiaohongshu, and videos from Bilibili, to Photos, or hand a link to your Mac or your own server to download.
<!-- Release placeholder (README-3): once the phone apps are released, replace the sentence above with where to get each one and how to install it (the same information as README-2). -->
<!-- When the phone apps are released: what this section used to say under “What it can do” and “Limits” is in the README before the commit that postponed the phone apps. Bring it back and check it against how things are then. -->

## Self-hosting the web version

New in 1.0. Captae also runs on your own NAS, VPS or a cloud platform, opened in a browser: downloads are stored on the server, and you watch, trim and convert them in the browser with the same interface as the desktop app. It has one owner and signs in with passkeys.
How to do it, what it costs and what to watch out for on the public internet are all in the [deployment guide](docs/DEPLOY.en.md). There are three ways:

| | Good for | How to start |
|---|---|---|
| **Docker** | A NAS, a VPS or a computer that's always on | One `compose.yaml`, see below; three ready-made ways to get https (reverse proxy, Cloudflare Tunnel, Tailscale) |
| **Railway** | Not wanting to run a machine | [Section 3 of the deployment guide](docs/DEPLOY.en.md#railway), with Railway's command line and `deploy/railway/railway.ts` in the repository |
| **Cloudflare** | Not wanting to run a machine, light use (it sleeps when nobody's using it) | [Section 4 of the deployment guide](docs/DEPLOY.en.md#cloudflare), `npx wrangler deploy` in `deploy/cloudflare/`; files live in your own R2 bucket, and it needs the Workers Paid plan |

> There are no one-click deploy buttons for Railway and Cloudflare yet; follow the commands in the deployment guide.
<!-- Release placeholder (README-5): once the Railway template has been created and published in the Railway console, add the Deploy button to the Railway row. -->
<!-- Release placeholder (README-6): once the Cloudflare Deploy button has been tried and works (it needs the public image first), add it to the Cloudflare row; if it doesn't work, keep the current wording. -->

```sh
mkdir captae && cd captae
curl -fsSLO https://raw.githubusercontent.com/sol1560/Captae/main/deploy/docker/compose.yaml
docker compose up -d
docker compose logs captae | grep CAPTAE_CLAIM_CODE     # the claim code, asked for when you first open http://localhost:8787
```

The first time you open it: enter the claim code (it proves you're the one who deployed it) → create a passkey → save the 8 recovery codes → enter a proxy (you can skip this) → the main interface.

**Connecting the browser extension to your own server**: click the Captae icon in the toolbar › “Connect my Captae server”, enter the server's address, then check the pairing code on the server's page and click “Allow”. After that, “Download to” in the panel lets you choose “This computer” or “My server”.
For a site you need to be signed in to, hand its sign-in to the server from the panel while on that site's page. The steps and what to watch out for are in [section 11 of the deployment guide](docs/DEPLOY.en.md#extension).

Limits:

- **Passkeys only work over https (or on `http://localhost`)**. If you open it at a local-network address like `http://192.168.x.x:8787`, either set up https or use an access password instead (over http it's sent in plain text, so only do that on your home network).
- **Different from the desktop app**: there's no sign-in window (for sites that need sign-in, upload a `cookies.txt` or hand over the sign-in with the extension); no clipboard prompt, no in-app updates (update by replacing the image) and no “AI assistant” page (AI assistants connect to Captae on a computer); “Show in Finder” becomes “Download to this device”;
  the player is the browser's own, without saving a frame; and the extension's “Save page”, “Clone site” and “Send to AI” still go to Captae on your computer, not the server.
- **Codecs your browser can't play** (HEVC, AC3 and others, depending on the browser): Captae says whether it's the picture or the sound that can't play and offers “Download to this device” and “Make a playable copy”.
- **Speech to text and visual search aren't in the default image**. They need the `full` image (larger; 2 GB of memory or more is recommended), and visual search is off by default on a server.
- From a data-center address, some video sites ask for verification or refuse to be read, so you may need a proxy.
- Captae blocks links that lead into your local network, including redirects the download tools follow. On the public internet, or when your local network has unprotected services, add a second line of defence: lock down the container's outbound traffic as in [section 2.4 of the deployment guide](docs/DEPLOY.en.md#egress). What it defends against and what it doesn't is in [section 12](docs/DEPLOY.en.md#security).
- Not verified: real Synology, QNAP or other NAS devices; real fingerprint or face authentication (tests used the browser's virtual authenticator); Safari, Firefox and mobile browsers.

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
cargo test -p captae-api -p captae-server         # the backend API and the web version's server program
cd apps/desktop && npm run build:web              # the web version's UI (dist-web/)
deploy/docker/build.sh --platforms linux/amd64 --variants default   # build the server image locally (needs Docker; --help lists every option)
```

Phone apps (you need Xcode and xcodegen; Android needs the Android SDK and NDK):

```
cargo test -p captae-mobile -p captae-remote      # the phone apps' Rust core and the layer that talks to a computer
scripts/mobile/build-rust-ios.sh                  # iOS: build the Rust core, then cd apps/ios && xcodegen generate and open Captae.xcodeproj in Xcode
scripts/mobile/build-rust-android.sh              # Android: build the Rust core
scripts/mobile/android-engine/build.sh            # Android: build the download engine used on the phone (Python, yt-dlp, FFmpeg, QuickJS)
cd apps/android && ./gradlew :app:assembleDebug   # Android: build the APK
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
cargo install tauri-cli --version "^2.12" --locked   # only once
scripts/build-release.sh                          # builds for this Mac's chip: prepares the bundled programs, builds the dmg and checks it; strips local paths at build time (the app doesn't contain the packager's user name); building the dmg needs Python 3.11 or later, and building the bundled aria2 from source needs pkg-config, plus nasm on Intel Macs
                                                  # signs automatically and submits to Apple for notarization when a Developer ID certificate is in the keychain and notarization credentials are set up (see section 12 of docs/DESIGN.md)
```

More, all in Chinese: handoff notes `HANDOFF.md` (current state, testing status, what's not done yet), design and architecture `docs/DESIGN.md`, UI guidelines `docs/design/README.md`, motion guidelines `docs/MOTION.md`, localization `docs/I18N.md`,
licensing and business model `docs/LICENSING.md`. In English: deployment `docs/DEPLOY.en.md`, how to report security problems `SECURITY.md` (both languages), and instructions for AI assistants `skills/captae/SKILL.md`.

## License

Captae's own code is licensed under AGPL-3.0-or-later (`LICENSE`). The yt-dlp, FFmpeg and aria2 bundled in the installer are standalone programs that keep their own licenses (including GPL).
libmpv (mpv, GPL-2.0-or-later), used by the player in the macOS version, is a library loaded into Captae's process. The visual search model, SigLIP 2 (Google, Apache-2.0), is downloaded when you first use it and isn't in the installer.
Open-source components, fonts and images used in the interface, and what the server image and the phone apps include, are listed in `THIRD_PARTY_NOTICES.md` and `licenses/`.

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
