---
title: "Self-hosted video downloaders: Captae, MeTube, Tube Archivist, Pinchflat"
description: Which video downloader should you run on a NAS or VPS? Captae, MeTube, Tube Archivist and Pinchflat compared on sites, subscriptions, library, Plex and Jellyfin support, and memory use.
slug: self-hosted-video-downloader
date: 2026-12-30
updated: 2026-12-31
faq:
  - q: Which self-hosted video downloader needs the least memory?
    a: Captae's default image can download and play with 1 core and 512 MB of memory. Tube Archivist asks for about 2 GB for small setups and about 4 GB for larger ones. MeTube and Pinchflat each run as a single container and don't state a memory requirement.
  - q: How do I send YouTube channels to Plex or Jellyfin automatically?
    a: Pinchflat is the closest match because it was designed for media centers. Tube Archivist has Plex and Jellyfin plugins. Captae doesn't arrange files for media servers yet.
  - q: Are these downloaders open source?
    a: Yes, all four. Captae, MeTube and Pinchflat use AGPL-3.0, and Tube Archivist uses GPL-3.0.
---

Put a downloader on a machine that's always on, and any phone, tablet or computer can use it from a browser, with every video in one place. All four tools here are open source and run in Docker. We make Captae. Facts about the others come from their repositories, checked on December 30, 2026.

## Side by side

| | Captae | MeTube | Tube Archivist | Pinchflat |
|---|---|---|---|---|
| Made for | Downloading, searching, editing | Pasting links | Archiving YouTube channels | Feeding channels to a media center |
| Sites | Over 1,000 | Whatever yt-dlp supports | YouTube | YouTube |
| Subscriptions | YouTube, Bilibili, podcasts | Channels and playlists | YouTube channels | YouTube channels and playlists |
| Play in the browser | Yes | Stops once the file is written | Yes, and tracks what you've watched | Not what it's designed for |
| Search subtitles | Yes | No | Yes | Not mentioned |
| Edit, convert, make subtitles | Yes | No | Not mentioned | Not mentioned |
| SponsorBlock | Yes, on YouTube, off by default | Through yt-dlp options | Yes | Yes |
| Plex and Jellyfin | No | With your own file name templates | Plugins | Yes, a main feature |
| Sign-in | Passkey or access password | Add it at your reverse proxy | Username and password | Optional username and password |
| Multiple users | No, one owner | Not mentioned | Has read-only users | Not mentioned |
| License | AGPL-3.0 | AGPL-3.0 | GPL-3.0 | AGPL-3.0 |

## Captae: when downloading is only the start

The server version has the same interface as the desktop app, so you can search subtitles, watch, cut a clip and convert files in the browser. With the extension installed in a desktop browser, a click on a web page can tell the server to download it. The default image runs with 1 core and 512 MB of memory, on amd64 and arm64.

Its limits are clear too. It's for one person and doesn't arrange files for Plex. Speech to text and visual search need the `full` image, which wants 2 GB of memory or more. We haven't tested it on a real Synology or QNAP yet.

## MeTube: the simplest

One `docker run` and you're going. Paste a link, choose a format, download, and subscribe to channels if you like. The project says plainly that its job ends when the file is written. A new image is published for every stable yt-dlp release. It has no sign-in of its own, so add authentication in front of it before exposing it to the internet.

## Tube Archivist: a serious YouTube archive

It indexes YouTube videos along with channels, playlists, subtitles and comments, and remembers what you've watched. It's heavier, since it also needs ElasticSearch and Redis, and you can't choose how media files are named.

## Pinchflat: for Plex, Jellyfin and Kodi

Set the rules once and it runs by itself. It downloads new videos, names them your way, can delete old ones, and can serve podcast RSS feeds. It only handles YouTube. The latest stable release in its repository is from September 2025, so check on the project before you commit to it.

## Which one to pick

Use Captae for many different sites and for finding and cutting clips. Use MeTube if a box to paste links into is enough. Use Tube Archivist to keep YouTube channels, and Pinchflat to feed Plex or Jellyfin. They can share a machine as long as their ports don't clash.

Setup steps for Captae are in the [deployment guide](https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.en.md). If you only need something on your computer, see [9 video downloaders compared](/en/compare/best-video-downloaders/).

## Sources

- [MeTube repository](https://github.com/alexta69/metube), [subscriptions](https://github.com/alexta69/metube/wiki/Subscriptions)
- [Tube Archivist repository](https://github.com/tubearchivist/tubearchivist)
- [Pinchflat repository](https://github.com/kieraneglin/pinchflat), [releases](https://github.com/kieraneglin/pinchflat/releases)
- [Captae deployment guide](https://github.com/sol1560/Captae/blob/main/docs/DEPLOY.en.md)
