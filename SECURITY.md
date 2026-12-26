# Security policy

## Supported versions

| Version | Security fixes |
| --- | --- |
| Newest 1.x release | Yes |
| Older releases | No, please update |

## Report a vulnerability

Please report vulnerabilities privately through [GitHub Security Advisories](https://github.com/Git-Aarya/LogiFeather/security/advisories/new) and not in a public issue. If the form is not available, open an issue that asks for a private contact and leave out all details.

Helpful information:

- the version, and how you got the executable
- the steps or a file that shows the problem
- what an attacker could achieve, and what access they need for it
- the device and the connection, if hardware is involved

Remove the shared key of Flow and device serial numbers from settings files before you send them.

LogiFeather is maintained in spare time. You will get an answer as soon as possible, and the report stays private until a fix is released.

Examples of problems in scope: access to a computer through Flow, reading clipboard text that Flow transfers, code execution through a crafted settings, profile or slot file without the user starting an action, and commands that can damage a device.

## What LogiFeather does and does not do

**On the computer**

- It runs with the permissions of a normal user. It never asks for administrator rights and installs no driver or service.
- It sends no telemetry, has no account and does not download updates.
- It uses Windows input hooks to run your button assignments. Smart Actions record keys and clicks only after you start a recording.
- Actions can start programs, open web addresses and type text with the permissions of your account. Import settings only from sources you trust.

**On the device**

- It contains no firmware update, DFU or bootloader commands.
- It writes to onboard memory only when you write, copy or restore a slot. Each write is read back and compared.
- If the memory layout is not known or a checksum is wrong, onboard profiles are not changed.

**On the network**

- Flow is the only network function. It is off by default, and no port is open while it is off.
- While Flow is on, LogiFeather listens on the chosen port. Clipboard text is encrypted with AES-256-GCM. The key is derived from the shared key with PBKDF2, and a new random challenge for every transfer prevents replays.
- Use Flow only in networks you trust, and choose a long shared key.
- The settings file and its exports contain the shared key in plain text.

## Check a download

Releases are built by [GitHub Actions](.github/workflows/release.yml) from the tagged source. Compare the checksum of the executable with the `.sha256` file of the same release:

```powershell
Get-FileHash .\logifeather-windows-x64.exe -Algorithm SHA256
```
