# Development signing key

`paperust-development-signing-key.pem` is the private half of the **development** key
(`paperust_platform::firmware::signature::DEV_KEY`, id `759b6640`). It is committed on purpose:
local builds (`just fw`, which builds with the `dev-key` feature), the simulator and the tests
trust it, and `just sign IMAGE` signs with it when no other key is given, so that an image built
on any machine installs on a device running a local build.

Anyone can sign with it, so a release image never trusts it: release images are built with
`PAPERUST_RELEASE=1`, without `dev-key`, and trust only the release keys of `RELEASE_KEYS`,
whose private halves stay outside the repository (see `docs/RELEASE.md`). Never put another
private key here.
