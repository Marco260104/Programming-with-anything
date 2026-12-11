# Verifying the publisher

The Windows EXE has the product name in its metadata. Windows gets the verified publisher name from its Authenticode signature. A ZIP archive and its SHA-256 checksum allow integrity verification, while Windows still checks the signature on the executable. A valid public-trust signature identifies the publisher. SmartScreen can still warn about a new or unrecognized app.

## Sign Windows release binaries

After obtaining a trusted code-signing certificate, make it and its private key available to SignTool through the Windows certificate store or the provider's signing client. From a Windows SDK command environment with SignTool on PATH, run:

```powershell
powershell -File scripts/build-portable.ps1 -SigningCertificateThumbprint <certificate-thumbprint>
```

The script verifies the publisher signature and timestamp before putting that same EXE into the ZIP and computing the checksums. SignPath Foundation accepts applications from eligible open-source projects. For releases that must display your own publisher identity, use a public-trust certificate issued to that identity. See [Microsoft's signing options](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) and [SignPath Foundation](https://signpath.org/terms).

## Distribute on macOS

The universal bundle uses an ad hoc signature for local integrity. Before distributing a version that Gatekeeper can recognize on standard settings, sign the app with your Apple Developer ID Application certificate and hardened runtime, notarize it, staple the ticket, and rebuild the release ZIP and its checksum. See [Apple's notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
