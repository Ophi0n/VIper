# Reporting a security issue

Please send a short private report to [ophion.dev@proton.me](mailto:ophion.dev@proton.me) with **VIper security** in the subject. Avoid posting vulnerability details in issues, pull requests or community chat.

Include the affected release or commit, operating system, impact and the smallest safe reproduction you can provide. A synthetic input or a few redacted lines are helpful. Keep credentials, private paths, crash dumps, game files, saves and captures out of the report. Ask before sending attachments.

VIper is maintained occasionally. No version has guaranteed security support, and there is no guaranteed response or fix time. If you maintain a fork, assess and address relevant fixes independently. For a problem in another project, contact its maintainers through their own security channel.

## Checking a release

Use the [Ophi0n/VIper releases](https://github.com/Ophi0n/VIper/releases). When a release provides `SHA256SUMS.txt`, compare the hash for your download before extracting it.

```powershell
Get-FileHash .\*.zip -Algorithm SHA256
```

A matching hash checks the download against the posted file. It cannot establish who built the binary. Discard mismatched archives. Keep security protections enabled and avoid running binaries or commands from untrusted comments.

Test unfamiliar builds in a separate directory with a copy of your saves. Review local logs for personal information before sharing any excerpts.
