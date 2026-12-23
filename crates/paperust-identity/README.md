# paperust-identity

The certificate a device shows to LocalSend senders, made from a 32-byte P-256 key. A sender holds
the SHA-256 of the certificate against the fingerprint of the device's announce, so the certificate
is self-signed and the same key always gives the same one.

`Identity::from_key` signs it; `certificate` and `private_key` are the DER that a TLS library takes.
