# Library and game pages with information from IGDB

## Why

The launcher should feel like a real game library that looks finished without anyone choosing pictures by hand.

## What it does

- **Library:** a full-window grid of upright covers, with the sections on the left. One click opens the app's page, a double-click plays. Esc or "Library" goes back.
- **Page:** cover, name and genres on top of a banner picture. On the left a large screenshot, a strip of small ones and the description. On the right Play, the playtime, and the details: genres, publisher, developer, release date, platforms, links, and "Game metadata by IGDB".
- **Adding an app:** it appears at once, and its information follows a moment later. Apps that are already in the library are looked up too.
- **Wrong match:** Edit in Admin can search IGDB and pick another game, or "No match".
- **The admin's changes win:** names and pictures set by hand are never replaced.
- **Offline:** information and pictures are kept on the computer.
- **No match or no key:** the page shows the icon, name, playtime and Play, without empty boxes.
- **Admin:** Edit and Remove are under Play, only while Admin is unlocked.

Left out: Reviews, the "Global Rank" badge (IGDB's game data has no such rank) and "Claim it".

## Approaches

1. **Everyone enters their own IGDB key in Admin (chosen).** No server to run. Everyone who installs the launcher needs a free key.
2. A relay on the internet that holds one key. Works right after installing, but has to be hosted and kept running.
3. One key inside the program. Rejected: anyone could extract it.

## Constraints

- IGDB needs a Client ID and Client Secret from a Twitch account with two-factor login. It allows 4 requests per second, and its access tokens expire after about 60 days.
- IGDB allows storing its data locally.
- `library.json` files from older versions must keep loading.
- Only the app's name, or what the admin types into the search, is sent to IGDB.
- The window must work at its smallest size, 820 × 480.

## Calls made while writing this up

- **Careful matching:** a game is only taken automatically if its name, or one of its other names, equals the app's name, ignoring case, spaces and punctuation. If several do, the one with the most ratings wins. Otherwise there is no match, and the admin can pick one. Tools such as Discord would otherwise get the information of some random game.
- **Names:** a matched app takes IGDB's name only if it still has the name from its `.exe`, or from its previous match.
- **Pictures:** a picture chosen by hand is used before IGDB's cover, and that before the icon.
- **Key:** stored as plain text in the data folder, readable only by the user's account. Anyone using that account can read it.
- **No connection:** tried again every 5 minutes and at the next start. Only Admin shows a message about it.
- **New covers:** found apps are looked up again at every start and once a day, because covers change with the seasons. The old cover stays until the new one has been downloaded.
- **Keyboard:** Enter still plays the selected app. On a page, the left and right arrows change the screenshot.
- **Second click of a double-click:** it lands on the page that just opened, so a second press at the same place within 0.5 seconds plays the app instead of pressing what is there.
- **Small windows:** when the two columns do not fit, they are stacked with Play on top.
- **Platforms and links** are shown as words, not logos.
- At most 10 screenshots are kept for each app.
