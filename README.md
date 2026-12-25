<img src="icon.png" width="96" align="right" alt="">

# MiniHUD for Horizon

**Shows the info lines you choose and draws overlays such as light levels and ranges in the world.**

A port of the Fabric mod [MiniHUD](https://modrinth.com/mod/minihud) by **masa and sakura-ryoko** to [Horizon](https://playhorizon.dev), the Rust rewrite of Minecraft: Java Edition.

**This is a 1:1 port, not a lookalike.** It is translated from the original mod's own source code, not a new mod inspired by it. The goal is that you get the same mod people play on Fabric: the same features, the same screens and the same settings. Anything that still differs is listed under [Differences from the Fabric mod](#differences-from-the-fabric-mod).

![The light level overlay shows where mobs can spawn](screenshots/light.gif)

## Download

| Minecraft | Made for | Release | File |
| --- | --- | --- | --- |
| **26.4.1** | Horizon Nightly 2026-12-25 (`0342a42`) | [0.41.3-h3](https://github.com/ItsTheLemon/horizon-minihud/releases/tag/v0.41.3-h3) | [minihud-0.41.3-h3.hmod](https://github.com/ItsTheLemon/horizon-minihud/releases/download/v0.41.3-h3/minihud-0.41.3-h3.hmod) |
| **26.4.1** | Horizon Nightly 2026-12-24 (`ee172b7`) | [0.41.3-h2](https://github.com/ItsTheLemon/horizon-minihud/releases/tag/v0.41.3-h2) | [minihud-0.41.3-h2.hmod](https://github.com/ItsTheLemon/horizon-minihud/releases/download/v0.41.3-h2/minihud-0.41.3-h2.hmod) |
| **26.3** | Horizon Nightly 2026-12-20 (`c666da0`) | [0.41.3-26.3-h2](https://github.com/ItsTheLemon/horizon-minihud/releases/tag/v0.41.3-26.3-h2) | [minihud-0.41.3-26.3-h2.hmod](https://github.com/ItsTheLemon/horizon-minihud/releases/download/v0.41.3-26.3-h2/minihud-0.41.3-26.3-h2.hmod) |

Pick the file for the Horizon build you play on. Each file works only on the build it names.

**About the 26.3 file:** Horizon's launcher builds native mods only for the newest Nightlies, which are all Minecraft 26.4.1 (checked on 24 December 2026). The 26.3 file is for people who run their own developer build of Nightly 2026-12-20. With the normal launcher, take the 26.4.1 file.

## About

The F3 screen shows far more than you need and hides the game behind it. And some things it never shows: where mobs can spawn, how far your beacon reaches, or where a slime chunk is.

MiniHUD puts only the lines you choose in a corner of your screen. It also draws overlays in the world, such as light levels, ranges, chunk and structure boxes, and building guides. Out of the box you see the real time, your coordinates and facing. Everything else is a switch you turn on.

## Features

- **Info lines.** 64 lines to pick from: FPS, coordinates, speed, light level, biome, server TPS, mob caps, the block or mob you look at, horse stats, furnace XP and more. Each can have its own hotkey.
- **Light level overlay.** Numbers or markers on blocks show where mobs can spawn.
- **Range overlays.** See the reach of beacons, conduits and lightning rods.
- **Chunk overlays.** Slime chunks, region borders, spawn chunks, random tick areas, biome borders, a block grid and spawnable column heights.
- **Structure boxes.** Outlines of villages, mineshafts, monuments and other structures. Needs singleplayer or a server with Servux.
- **Shapes.** Draw spheres, circles, boxes, lines, cones and despawn or spawn spheres as building guides. Edit, save, import and export them.
- **Inventory preview.** Hold Left Alt to see inside a container or mob without opening it, once turned on.
- **Item tooltips.** Extra lines for bee nests, bundles, food, lodestone compasses and more, and previews of shulker boxes and maps.
- **Villager info.** Shows trades such as enchanted books above villagers, and zombie cure timers. Needs server data.
- **Your Fabric setup.** `minihud.json`, `malilib.json` and saved shapes are read and written.

## Getting started

1. Install the mod and join a world. You see a few lines in the top left.
2. Hold **H** and press **C** to open the settings.
3. On the info lines tab, turn on the lines you want.
4. On the renderers tab, turn on for example **overlayLightLevel**.
5. Press **H** to hide or show everything.

## Screenshots

Taken in game with this port, on Minecraft 26.4.1.

![Light levels on the ground at night](screenshots/overlay.jpg)
*Light levels on the ground at night*

![Info lines in the corner](screenshots/start.jpg)
*Info lines in the corner*

![The settings screen](screenshots/config.jpg)
*The settings screen*

## Keys

| Action | Default | What it does |
| --- | --- | --- |
| mainRenderingToggle | `H` | Shows or hides all of MiniHUD. |
| openConfigGui | `H + C` | Opens the settings. |
| inventoryPreview | `Left Alt` | Hold to preview a container. Turn on inventoryPreviewEnabled first. |
| inventoryPreviewToggleScreen | `Middle click` | Keeps the preview open. |
| moveShapeToPlayer | `not set` | Moves a shape to you. |
| shapeEditor | `not set` | Opens the shape editor. |

## Commands

| Command | What it does |
| --- | --- |
| `minihud-seed <seed>` | Type it in chat to give the mod the world seed for the slime chunk line and overlay on a server. |

## Settings

<details>
<summary><b>Generic</b> (17)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| mainRenderingToggle | on | All lines and overlays. |
| hudAlignment | Top Left | Which corner the lines sit in. |
| fontScale | 0.5 | Size of the text. |
| useTextBackground | true | Dark box behind each line. |
| useFontShadow | false | Text shadow. |
| textPosX | 4 | Distance from the side. |
| textPosY | 4 | Distance from the top or bottom. |
| requireSneak | false | Show lines only while you sneak. |
| dateFormatType | Regular | Format of the real time line. |
| lightLevelRange | 24 | How far the light overlay reaches. |
| lightLevelRenderThrough | false | Show light numbers through walls. |
| inventoryPreviewEnabled | false | Turns the inventory preview on. |
| shulkerBoxPreview | false | Shows a shulker box's content on its tooltip. |
| bundleTooltips | true | Count of items in a bundle. |
| hudDataSync | false | Gets weather, seed and more from a Servux server. |
| entityDataSync | false | Gets container and mob data from a Servux server. |
| entityDataSyncBackup | false | Asks the server for that data with vanilla queries, which needs operator rights. |

</details>

<details>
<summary><b>Info lines</b> (8)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| infoTimeIRL | on | Real date and time. |
| infoCoordinates | on | Your position. |
| infoFacing | on | Which way you face. |
| infoFPS | off | Frames per second. |
| infoLightLevel | off | Light where you stand. |
| infoBiome | off | The biome. |
| infoServerTPS | off | Server speed. |
| infoSlimeChunk | off | Whether this is a slime chunk. |

</details>

<details>
<summary><b>Renderers (all other options are in the H + C screen)</b> (7)</summary>

| Setting | Default | What it does |
| --- | --- | --- |
| overlayLightLevel | off | Light level markers. |
| overlayBeaconRange | off | Beacon reach. |
| overlaySlimeChunks | off | Slime chunk boxes. |
| overlayStructureMainToggle | off | Structure boxes. |
| overlaySpawnableColumnHeights | off | Highest spawnable spot per column. |
| shapeRenderer | off | Your shapes. |
| debugChunkBorder | off | Chunk borders. |

</details>

## Differences from the Fabric mod

- These switches draw nothing, because Horizon has no renderer for them: debugSupportingBlock, debugSkylightSectionsEnabled, debugChunkLoading, debugChunkSectionOctree, debugChunkSectionPaths and debugChunkSectionVisibility.
- debugDataMainToggle and the 13 debug data views (paths, brains, POI, raids, game events and so on) do nothing.
- Both numbers in the loaded chunks line are the same.
- On a server without Servux some lines have no data, such as weather. Structure boxes and villager info do not show there.
- Structure boxes are limited, so with very many nearby only the closest are drawn.

## Multiplayer

Overlays that show structures, spawns or other hidden things may not be allowed on some servers. All overlays start off. Some servers may not allow some of these features, and an anticheat may flag them. Check the server's rules before you use it there.

## Questions

**Why is there no weather on my server?**  
The server does not send it. You need Servux on the server and **hudDataSync** on.

**How do I hide it for a moment?**  
Press **H**.

**Do I need another mod for the settings?**  
No. MaLiLib is included.

## Install

1. Download the file for your Horizon build from the table at the top.
2. Put it in the `horizon-native-mods` folder of your instance and turn it on in the Horizon launcher.
3. Start the game. The launcher builds the mod and asks you to allow native code. Native mods run with your user rights, so only allow ones you trust. All the source is here to read.

**Build it yourself:** `horizon-launcher native-build path/to/horizon-minihud`. The `main` branch is for Minecraft 26.4.1, and the [`mc-26.3`](https://github.com/ItsTheLemon/horizon-minihud/tree/mc-26.3) branch is for 26.3.

## Credits

The idea, the design and the original code of MiniHUD belong to **masa and sakura-ryoko**. They don't make, endorse or support this port, so please report its problems [here](https://github.com/ItsTheLemon/horizon-minihud/issues) and not to them.

- Original mod: [Modrinth](https://modrinth.com/mod/minihud), [source code](https://github.com/sakura-ryoko/minihud), LGPL-3.0
- MaLiLib: by masa and sakura-ryoko, [LGPL-3.0](https://github.com/sakura-ryoko/malilib), ported along with it
- Horizon port: [ItsTheLemon](https://github.com/ItsTheLemon), written with the help of AI (Claude)

## Licence

LGPL-3.0, the same as the original: [LICENSE](LICENSE). Bundled libraries keep their own: [LICENSE-malilib](LICENSE-malilib). The icon is cut from a screenshot of this port and isn't the original's logo.

Not an official Minecraft product. Not approved by or associated with Mojang or Microsoft.
