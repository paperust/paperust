# paperust-update

The firmware update over Wi-Fi, up to the image on the card. A product crate of
[paperust](../../README.md), used by the firmware and the simulator.

- A **check** reads the signed manifest of the latest release (`paperust-release.txt`) from the
  first source that gives a good one, and compares its version with the running one.
- A **download** writes the image of this board to `update.bin.part` in the data folder, and names
  it `update.bin` once its size and SHA-256 are those of the manifest. A source with another image
  is passed over for the next one.
- Installing `update.bin` is the update from the card, with all its checks (docs/RELEASE.md).

The sources are GitHub Releases over HTTPS and the mirror `dl.paperust.com` over HTTP. The
signature of the manifest covers the version and the digest of the image, so a server or anyone
between can hold an update back but not change it or offer an old version as new.

The platform steps `Driver` from its main loop with the service the application wants
(`Service::ReleaseCheck`, `Service::ReleaseDownload`) and passes the news on as
`NetEvent::Release`. TLS comes from the platform, through `paperust_net::fetch::Connect`.
