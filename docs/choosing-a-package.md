# Choosing a package

For administrators who provide ElevenClock-rs to other people.

| Package | Choose it when |
| --- | --- |
| Installer | Your deployment tool delivers and upgrades software for each user. See the [installer deployment guide](installer-deployment.md) |
| Managed ZIP | You want to replace one file on a central share and let a launcher update each user's copy. See the [managed deployment guide](managed-deployment.md) |
| Portable ZIP | A single user wants to run the app without installing it. It has no uninstaller and no uninstall entry to detect |

Use the managed deployment when many users should run one maintained version, and some of
them are sometimes offline or off the VPN. You replace a file in one place; each user's
copy follows at their next launch or sign-in.

If users look after their own machines, point them to the installer or the portable ZIP
instead (see [Install](../README.md#install)). Neither needs a share.

