# Platform

This file says which platforms the app supports, what the app may change in Windows, and where the app keeps its data. The rules in [ARCHITECTURE.md](./ARCHITECTURE.md) and [CODE.md](./CODE.md) also apply to Windows code. [AUDIO.md](./AUDIO.md) covers the audio streams, and [CI_CD.md](./CI_CD.md) covers builds.

## Supported platforms

- Windows 10 and Windows 11, x64 only.
- The library fails to compile on every other target.
- Before you claim that the app supports a Windows version, verify that every dependency supports it.

## User mode

The app runs in user mode and is self-contained.

- Run everything in user mode. The app needs no administrator rights.
- Never create, bundle, modify, install, or sign a driver.
- Do not use APOs for DSP.
- Use WASAPI only for capture and rendering. Use the native Core Audio APIs for endpoint management.
- Do not run external utilities or scripts at runtime.
- Never change the priority of `audiodg.exe` or another system process.
- Never change the settings of an unrelated speaker.
- Do not add cloud features or telemetry. The only network request is the update check, which asks GitHub for the list of releases, and the app makes it only when the user selects Check for updates.

## Third-party software

VB-CABLE is optional third-party donationware. The app never bundles, downloads, or installs it.

Plugins are third-party code that the user installs. The app never bundles, downloads, or installs a plugin. It loads only the file that the user selected, from its saved full path, into its own process.

## Registry

The only persistent registry entry that the app may write is the per-user Run value for the opt-in Start with Windows setting.

## Data storage

The app keeps its data in `%LOCALAPPDATA%\MicProcessor\`. The data directory is local, not roaming, because endpoint IDs belong to one computer.

```text
settings.json
settings.json.bak   # A settings file that the app could not use
settings.json.tmp   # The temporary file of an atomic write
profiles\           # One file for each profile, named after it, with the same backup and temporary files
app.log             # The log
app.log.1           # The previous log, up to 1 MiB
```

- Resolve every data path through the `storage` module. Do not rely on the working directory.
- Validate every name from the user or a file before it becomes part of a path, so that no path leaves the data directory.
- Never log the data path, because paths usually contain the user name.

## Platform checklist

- [ ] The change runs in user mode, needs no administrator rights, and adds no driver, APO, external utility, or script.
- [ ] Capture and rendering use WASAPI, and endpoint management uses the native Core Audio APIs.
- [ ] No change touches the priority of a system process or the settings of an unrelated speaker.
- [ ] The only persistent registry entry is the per-user Run value for Start with Windows.
- [ ] VB-CABLE and plugins stay optional, and the app never bundles, downloads, or installs them.
- [ ] Every data path resolves through the `storage` module, and no log contains it.
- [ ] Each name that becomes part of a path is validated, and no path leaves the data directory.
- [ ] Each claimed Windows version is verified against the dependencies.
