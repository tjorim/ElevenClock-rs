# Choosing a package

For administrators who provide ElevenClock-rs to other people. Each release has three
packages with the same app.

| Package | Choose it when |
| --- | --- |
| Installer | Your deployment tool delivers and upgrades software for each user. See the [installer deployment guide](installer-deployment.md) |
| Managed ZIP | You want to replace one file on a central share and let a launcher update each user's copy. See the [managed deployment guide](managed-deployment.md) |
| Portable ZIP | A single user wants to run the app without installing it. It has no uninstaller and no uninstall entry to detect |

## All packages

- **Windows.** Stock Windows 11 on x64. Windows 10, ARM64 and Insider builds are not
  supported.
- **No elevation.** Each package runs for one Windows account, without administrator
  rights. A deployment manager is an organizational role, not a Windows administrator
  account.
- **One kind per account.** Do not mix them. The installer and the managed launcher use the
  same folder, and each refuses to work while the other's copy is there. To change over,
  see [switching to the installer](installer-deployment.md#switch-from-a-managed-or-portable-copy)
  or [do not mix installs](managed-deployment.md#do-not-mix-installs).
- **Unsigned.** The files are not code-signed yet, so Windows may warn.

## When to use the managed ZIP

Use the managed deployment when many users should run one maintained version, and some of
them are sometimes offline or off the VPN. You replace a file in one place; each user's
copy follows at their next launch or sign-in.

If users look after their own machines, point them to the installer or the portable ZIP
instead (see [Install](user-guide.md#install)). Neither needs a share. The portable ZIP also works
when a browser or policy blocks the installer download.

The managed ZIP holds the app and a launcher that keeps each user's local copy up to date,
with a user `README.txt` and a deployment-manager `README-MANAGER.txt`.
