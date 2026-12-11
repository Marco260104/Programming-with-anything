# Code signing policy

Programming with anything is preparing to apply for free code signing from [SignPath.io](https://signpath.io/) using a certificate from [SignPath Foundation](https://signpath.org/). Approval and signing are pending. Current public Windows downloads are unsigned.

- **Maintainer and release approver:** [Marco Torres (@Marco260104)](https://github.com/Marco260104) maintains the repository, reviews contributions, and would approve each signing request.
- **Signing scope:** The project’s own Windows executable built from tagged source in this repository. The standalone download and the Windows ZIP will contain the same signed executable if signing is activated.
- **Privacy:** See the [privacy policy](../PRIVACY.md). The app does not send project contents to an AI service. Users choose what to copy and paste into their service.

The proposed signing process requires multifactor authentication for the maintainer accounts, a build with verifiable origin, and human approval before signing a release. Recheck the signed EXE and regenerate checksums before publishing. Do not replace the published contents of an existing version with a different binary.

## Proposed GitLab.com build

The project's GitHub repository remains its home and download location. A public GitLab.com build repository can receive the same reviewed source and release tags using ordinary Git pushes. The GitLab job runs tests and packages the Windows executable on a GitLab-hosted Windows runner. It does not publish artifacts to GitHub or submit them to SignPath.

Before using it, protect the default branch and version tags in the GitLab project, confirm the hosted runner is available, and run a pipeline manually on the protected default branch. Use a successful GitLab job as build evidence in the application. If SignPath accepts the project, link its trusted GitLab.com integration to that build repository and require maintainer approval before signing. See [SignPath's GitLab integration](https://docs.signpath.io/trusted-build-systems/gitlab).

## Verify the publisher

The Windows EXE has the product name in its metadata. Windows gets the verified publisher name from its Authenticode signature. A ZIP archive and its SHA-256 checksum allow integrity verification, while Windows still checks the signature on the executable. A valid public-trust signature identifies the publisher. SmartScreen can still warn about a new or unrecognized app.

## Sign Windows release binaries

After obtaining a trusted code-signing certificate, make it and its private key available to SignTool through the Windows certificate store or the provider's signing client. From a Windows SDK command environment with SignTool on PATH, run:

```powershell
powershell -File scripts/build-portable.ps1 -SigningCertificateThumbprint <certificate-thumbprint>
```

The script verifies the publisher signature and timestamp before putting that same EXE into the ZIP and computing the checksums. SignPath Foundation accepts applications from eligible open-source projects. For releases that must display your own publisher identity, use a public-trust certificate issued to that identity. See [Microsoft's signing options](https://learn.microsoft.com/windows/apps/package-and-deploy/code-signing-options) and [SignPath Foundation](https://signpath.org/terms).

## Distribute on macOS

The universal bundle uses an ad hoc signature for local integrity. Before distributing a version that Gatekeeper can recognize on standard settings, sign the app with your Apple Developer ID Application certificate and hardened runtime, notarize it, staple the ticket, and rebuild the release ZIP and its checksum. See [Apple's notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution).
