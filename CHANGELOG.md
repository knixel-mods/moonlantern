# Changelog

## v0.3.0

**Download:** `moonlantern-0.3.0-linux-x86_64.tar.gz`. If you already run 0.2.1 or newer, MoonLantern offers this update by itself when it starts.

- **Multiplayer packs**: a new 👥 Multiplayer menu. **Export pack…** saves your active mods in load order, plus always-loaded packages, with their exact versions (size and SHA-256), and, if you choose **Load order + mod files** (instead of **Load order only**), the mod files, into one `.moonlantern-pack.zip`. Every pack has a readable `Mod list.txt` with each mod's version, author and file, so friends who don't use MoonLantern know what to download. **Import pack…** (or dropping the pack on the window) first shows what will change, then installs the pack as a new profile and saves its order to the game. If you already have another version of a mod, the pack's version replaces it (the old file goes to the trash). If any file in the pack doesn't match its fingerprint, nothing is installed. Share packs only with your co-op group and respect mod authors' permissions.
- **Works with BG3 Mod Manager** (Windows): friends on Windows open your pack in BG3 Mod Manager with **File → Import Order & Mods from Archive**, so mixed Linux/Windows groups can share one file. Saved order files (📋 Orders) load there too. MoonLantern can import BG3 Mod Manager's order files (.json) and its exported zips (order + mods) as a new profile.
- **What's new after updating**: after an update, MoonLantern shows once what changed, including versions you skipped, so you don't have to look it up on GitHub or Nexus. It works offline. You can open it again from About → What's new.
- **Always-loaded packages stay in view**: packages that replace game files now have their own section pinned below the inactive mods, instead of sitting at the very end of that list, where a long list of inactive mods hid them.
- **Top buttons no longer overlap** in a smaller window: the bar now measures its buttons and moves them onto a second row as soon as they stop fitting.

## v0.2.2

**Download:** `moonlantern-0.2.2-linux-x86_64.tar.gz`.

- **App icon shows up after installing**: on many desktops (GNOME on Fedora among them) MoonLantern didn't appear in the app menu or app grid after running `./install.sh`, because the desktop couldn't find the program in `~/.local/bin`. The menu entry now points to the program's full location. **Installed with `./install.sh` before?** Run `./install.sh` from this version's folder once to fix your menu entry (the built-in updater only replaces the program, not the menu entry). Nothing else changed.

## v0.2.1

**Download:** `moonlantern-0.2.1-linux-x86_64.tar.gz`. If you already run 0.2.0, MoonLantern offers this update by itself when it starts.

- **Runs on older Linux versions**: 0.2.0 only started on very new distros (it needed glibc 2.44), so it failed on older Bazzite, SteamOS and similar systems with a "GLIBC_2.44 not found" error. This version works on any distro with glibc 2.35 or newer (Ubuntu 22.04 and later, Fedora 36 and later, current Bazzite and SteamOS). Nothing else changed.

## v0.2.0

**Download:** `moonlantern-0.2.0-linux-x86_64.tar.gz`. If you already have MoonLantern 0.1.0, it offers this update by itself when it starts (green ⬆ button).

- **Select several mods**: Ctrl-click to add or remove a mod, Shift-click to select a range, just like in a file manager. Drag the selection to move it in the load order or to turn it on or off, or use the buttons (up/down, To top, To bottom, Turn on, Turn off) on all of them at once.
- **Profiles**: keep several named load orders and switch between them from the 👤 button next to Save order. Switching writes that order to the game straight away (with the usual backup). Save order also updates the active profile. New, Rename and Delete (to the trash) are in the same menu. On first start, your current order becomes the "Default" profile. Profiles are stored in `~/.config/moonlantern/profiles/` in the same format as saved order files.

## v0.1.0 — first public release

MoonLantern is a mod manager for Baldur's Gate 3 on Linux.

**Download:** `moonlantern-0.1.0-linux-x86_64.tar.gz` (not the "Source code" files, which GitHub adds to every release for developers). Unpack it and run `./install.sh`, or just run `./moonlantern` from the unpacked folder. You need a 64-bit Linux PC (x86_64).

### What it does
- Finds the game on its own: Steam (normal, Flatpak, Snap), Heroic, Lutris and Bottles, for both the native Linux version and the Windows version through Proton.
- Shows your load order and installed mods; drag to reorder, double-click to turn mods on or off.
- Checks requirements and can fix the order for you. Parts of the game itself (GustavX, CrossplayUI, PhotoMode…) are recognised and never reported as missing.
- Adds mods from `.pak` files or `.zip`, `.7z` and `.rar` downloads, by button or by dropping them on the window.
- Asks which one to keep when a download contains several versions of the same mod.
- Backs up your old order on every save, and can lock the order file so the game can't reset it.
- Installs and updates the Script Extender (Windows version through Proton).
- Saves load orders to files and loads them again.
- Updates itself: checks for new MoonLantern versions when it starts.

### Good to know
- This is an early version. Found a problem? Please [open an issue](https://github.com/knixel-mods/moonlantern/issues).
- The `.sha256` file is the download's fingerprint. MoonLantern's updater uses it to check future downloads; you can check this one with `sha256sum -c moonlantern-0.1.0-linux-x86_64.tar.gz.sha256`.
