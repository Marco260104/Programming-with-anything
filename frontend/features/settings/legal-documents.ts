/** In-app legal copy. PRIVACY.md, TERMS.md, and LICENSE must stay identical. */

export type LegalDocumentId = 'privacy' | 'terms' | 'license';

export interface LegalDocument {
  id: LegalDocumentId;
  title: string;
  markdown: string;
}

export const LEGAL_DOCUMENTS: Record<LegalDocumentId, LegalDocument> = {
  privacy: {
    id: 'privacy',
    title: 'Privacy policy',
    markdown: `# Privacy policy

Effective date: 30 October 2026

## Scope

This policy covers the Programming with anything desktop app and its bundled browser companion. The app runs locally and does not require a Programming with anything account.

## Data stored on your device

Programming with anything does not collect, sell, share, or receive your personal data through its own services. Conversation and project content is sent to a provider only when you choose to use that provider; the provider's own policies then apply.

Programming with anything stores conversation history, settings, workspace references, approved folders, task state, and recovery data on your computer. API credentials are stored through the operating system's secure credential storage when it is available. Local diagnostics and recovery files can contain paths, provider status, or conversation-related details; review them before sharing.

The maintainers do not receive local chats, files, credentials, or diagnostics through a Programming with anything telemetry or analytics service. Local data remains until you delete it or remove the app's data directory; uninstalling may not remove that directory automatically.

## Information sent to services you choose

When you send a prompt, conversation context, attachment, or project excerpt through a signed-in provider session or API, that provider receives the content needed to answer. If you enable tools or automation, tool results and follow-up instructions may also be sent to the selected model. The provider's own privacy policy, retention settings, terms, and account plan apply.

For API chats, the desktop process sends the stored API credential to the configured API endpoint. Credentials are not placed in the renderer or sent to Programming with anything maintainers. A custom endpoint is controlled by whoever operates that endpoint.

## Network requests

The app checks GitHub Releases for updates and downloads a verified update when you request installation. GitHub receives ordinary network request metadata for those requests. The app may also contact providers or services you explicitly configure, such as model APIs, optional plugins, or skill sources.

## Browser companion

The companion reads supported provider pages in the integrated browser so the app can verify a session and deliver the work you submit. The provider page handles the conversation. The companion does not send your browsing history to Programming with anything maintainers and does not grant itself local file access.

## Your choices

Use only providers and endpoints you trust. Do not submit confidential, regulated, or third-party information unless your provider account and organization allow it. You can remove saved API credentials in Settings and delete local app data from your computer.

## Children

Programming with anything is not designed for children under 13.

## Changes and contact

If this policy changes, the repository copy and the in-app copy in Settings → General → Legal are updated together. Report privacy or security concerns through GitHub's private vulnerability reporting. Do not include credentials, private conversation text, or personal file paths.
`
  },
  terms: {
    id: 'terms',
    title: 'Terms of use',
    markdown: `# Terms of use

Effective date: 30 October 2026

These terms describe use of the Programming with anything desktop app. The source code is separately licensed under the Apache License 2.0 in LICENSE. These terms do not replace the terms of any provider or service you connect.

## Independent software

Programming with anything is an independent project maintained by its community of contributors. It is not affiliated with or endorsed by DeepSeek, Anthropic, OpenAI, OpenRouter, Kimi, Qwen, Z AI, or a browser vendor. Product and company names identify services users may choose to connect.

## Providers, accounts, and costs

Programming with anything does not collect your personal data through an account, analytics, or telemetry service. When you send content to a connected provider, that provider processes it under its own terms and privacy policy.

You are responsible for your provider accounts, API keys, model selection, usage, charges, and compliance with each provider's terms. A provider may change availability, prices, limits, or supported models. Programming with anything does not control provider services and cannot guarantee that a request will be accepted or completed.

## Projects and local capabilities

The current browser-session and local MCP workflow is designed for small project tasks. It can read or change files and run commands only when the corresponding project, folder, and capability have been made available in the app. These controls reduce accidental actions; they are not an operating-system sandbox or a security boundary against malicious code running as your user.

For large corporate repositories or workloads that require organization-wide access controls, audit, retention, or compliance guarantees, use your organization's approved direct model API or gateway and its enterprise controls. Programming with anything does not provide an enterprise control plane, compliance certification, or corporate service-level agreement. A direct API connection does not by itself make a workflow compliant; follow your organization's policies.

You are responsible for backups, reviewing proposed changes and commands, and ensuring that you have the right to share project content with the selected model provider.

## Generated content

Model output is produced by the provider you selected and may be incomplete or incorrect. Review it before relying on it, executing it, or sharing it. It is not professional legal, medical, financial, or security advice.

## Availability and warranty

Programming with anything is provided as-is without a paid service, uptime promise, or support contract. The Apache License 2.0 contains the software warranty disclaimer and limitation applicable to the source distribution. Nothing in these terms creates a provider relationship or guarantees that a model, account, or update service will remain available.

## Updates and changes

The app may check GitHub Releases for updates. These terms may change; the current version is published in this repository and in Settings → General → Legal.

## Contact

Use GitHub issues for product questions and GitHub's private vulnerability reporting for security issues.
`
  },
  license: {
    id: 'license',
    title: 'Apache License 2.0',
    markdown: `Apache License
                           Version 2.0, January 2004
                        http://www.apache.org/licenses/

   TERMS AND CONDITIONS FOR USE, REPRODUCTION, AND DISTRIBUTION

   1. Definitions.

      "License" shall mean the terms and conditions for use, reproduction,
      and distribution as defined by Sections 1 through 9 of this document.

      "Licensor" shall mean the copyright owner or entity authorized by
      the copyright owner that is granting the License.

      "Legal Entity" shall mean the union of the acting entity and all
      other entities that control, are controlled by, or are under common
      control with that entity. For the purposes of this definition,
      "control" means (i) the power, direct or indirect, to cause the
      direction or management of such entity, whether by contract or
      otherwise, or (ii) ownership of fifty percent (50%) or more of the
      outstanding shares, or (iii) beneficial ownership of such entity.

      "You" (or "Your") shall mean an individual or Legal Entity
      exercising permissions granted by this License.

      "Source" form shall mean the preferred form for making modifications,
      including but not limited to software source code, documentation
      source, and configuration files.

      "Object" form shall mean any form resulting from mechanical
      transformation or translation of a Source form, including but
      not limited to compiled object code, generated documentation,
      and conversions to other media types.

      "Work" shall mean the work of authorship, whether in Source or
      Object form, made available under the License, as indicated by a
      copyright notice that is included in or attached to the work
      (an example is provided in the Appendix below).

      "Derivative Works" shall mean any work, whether in Source or Object
      form, that is based on (or derived from) the Work and for which the
      editorial revisions, annotations, elaborations, or other modifications
      represent, as a whole, an original work of authorship. For the purposes
      of this License, Derivative Works shall not include works that remain
      separable from, or merely link (or bind by name) to the interfaces of,
      the Work and Derivative Works thereof.

      "Contribution" shall mean any work of authorship, including
      the original version of the Work and any modifications or additions
      to that Work or Derivative Works thereof, that is intentionally
      submitted to Licensor for inclusion in the Work by the copyright owner
      or by an individual or Legal Entity authorized to submit on behalf of
      the copyright owner. For the purposes of this definition, "submitted"
      means any form of electronic, verbal, or written communication sent
      to the Licensor or its representatives, including but not limited to
      communication on electronic mailing lists, source code control systems,
      and issue tracking systems that are managed by, or on behalf of, the
      Licensor for the purpose of discussing and improving the Work, but
      excluding communication that is conspicuously marked or otherwise
      designated in writing by the copyright owner as "Not a Contribution."

      "Contributor" shall mean Licensor and any individual or Legal Entity
      on behalf of whom a Contribution has been received by Licensor and
      subsequently incorporated within the Work.

   2. Grant of Copyright License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      copyright license to reproduce, prepare Derivative Works of,
      publicly display, publicly perform, sublicense, and distribute the
      Work and such Derivative Works in Source or Object form.

   3. Grant of Patent License. Subject to the terms and conditions of
      this License, each Contributor hereby grants to You a perpetual,
      worldwide, non-exclusive, no-charge, royalty-free, irrevocable
      (except as stated in this section) patent license to make, have made,
      use, offer to sell, sell, import, and otherwise transfer the Work,
      where such license applies only to those patent claims licensable
      by such Contributor that are necessarily infringed by their
      Contribution(s) alone or by combination of their Contribution(s)
      with the Work to which such Contribution(s) was submitted. If You
      institute patent litigation against any entity (including a
      cross-claim or counterclaim in a lawsuit) alleging that the Work
      or a Contribution incorporated within the Work constitutes direct
      or contributory patent infringement, then any patent licenses
      granted to You under this License for that Work shall terminate
      as of the date such litigation is filed.

   4. Redistribution. You may reproduce and distribute copies of the
      Work or Derivative Works thereof in any medium, with or without
      modifications, and in Source or Object form, provided that You
      meet the following conditions:

      (a) You must give any other recipients of the Work or
          Derivative Works a copy of this License; and

      (b) You must cause any modified files to carry prominent notices
          stating that You changed the files; and

      (c) You must retain, in the Source form of any Derivative Works
          that You distribute, all copyright, patent, trademark, and
          attribution notices from the Source form of the Work,
          excluding those notices that do not pertain to any part of
          the Derivative Works; and

      (d) If the Work includes a "NOTICE" text file as part of its
          distribution, then any Derivative Works that You distribute must
          include a readable copy of the attribution notices contained
          within such NOTICE file, excluding those notices that do not
          pertain to any part of the Derivative Works, in at least one
          of the following places: within a NOTICE text file distributed
          as part of the Derivative Works; within the Source form or
          documentation, if provided along with the Derivative Works; or,
          within a display generated by the Derivative Works, if and
          wherever such third-party notices normally appear. The contents
          of the NOTICE file are for informational purposes only and
          do not modify the License. You may add Your own attribution
          notices within Derivative Works that You distribute, alongside
          or as an addendum to the NOTICE text from the Work, provided
          that such additional attribution notices cannot be construed
          as modifying the License.

      You may add Your own copyright statement to Your modifications and
      may provide additional or different license terms and conditions
      for use, reproduction, or distribution of Your modifications, or
      for any such Derivative Works as a whole, provided Your use,
      reproduction, and distribution of the Work otherwise complies with
      the conditions stated in this License.

   5. Submission of Contributions. Unless You explicitly state otherwise,
      any Contribution intentionally submitted for inclusion in the Work
      by You to the Licensor shall be under the terms and conditions of
      this License, without any additional terms or conditions.
      Notwithstanding the above, nothing herein shall supersede or modify
      the terms of any separate license agreement you may have executed
      with Licensor regarding such Contributions.

   6. Trademarks. This License does not grant permission to use the trade
      names, trademarks, service marks, or product names of the Licensor,
      except as required for reasonable and customary use in describing the
      origin of the Work and reproducing the content of the NOTICE file.

   7. Disclaimer of Warranty. Unless required by applicable law or
      agreed to in writing, Licensor provides the Work (and each
      Contributor provides its Contributions) on an "AS IS" BASIS,
      WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or
      implied, including, without limitation, any warranties or conditions
      of TITLE, NON-INFRINGEMENT, MERCHANTABILITY, or FITNESS FOR A
      PARTICULAR PURPOSE. You are solely responsible for determining the
      appropriateness of using or redistributing the Work and assume any
      risks associated with Your exercise of permissions under this License.

   8. Limitation of Liability. In no event and under no legal theory,
      whether in tort (including negligence), contract, or otherwise,
      unless required by applicable law (such as deliberate and grossly
      negligent acts) or agreed to in writing, shall any Contributor be
      liable to You for damages, including any direct, indirect, special,
      incidental, or consequential damages of any character arising as a
      result of this License or out of the use or inability to use the
      Work (including but not limited to damages for loss of goodwill,
      work stoppage, computer failure or malfunction, or any and all
      other commercial damages or losses), even if such Contributor
      has been advised of the possibility of such damages.

   9. Accepting Warranty or Additional Liability. While redistributing
      the Work or Derivative Works thereof, You may choose to offer,
      and charge a fee for, acceptance of support, warranty, indemnity,
      or other liability obligations and/or rights consistent with this
      License. However, in accepting such obligations, You may act only
      on Your own behalf and on Your sole responsibility, not on behalf
      of any other Contributor, and only if You agree to indemnify,
      defend, and hold each Contributor harmless for any liability
      incurred by, or claims asserted against, such Contributor by reason
      of your accepting any such warranty or additional liability.

   END OF TERMS AND CONDITIONS

   APPENDIX: How to apply the Apache License to your work.

      To apply the Apache License to your work, attach the following
      boilerplate notice, with the fields enclosed by brackets "[]"
      replaced with your own identifying information. (Don't include
      the brackets!)  The text should be enclosed in the appropriate
      comment syntax for the file format. We also recommend that a
      file or class name and description of purpose be included on the
      same "printed page" as the copyright notice for easier
      identification within third-party archives.

   Copyright [yyyy] [name of copyright owner]

   Licensed under the Apache License, Version 2.0 (the "License");
   you may not use this file except in compliance with the License.
   You may obtain a copy of the License at

       http://www.apache.org/licenses/LICENSE-2.0

   Unless required by applicable law or agreed to in writing, software
   distributed under the License is distributed on an "AS IS" BASIS,
   WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
   See the License for the specific language governing permissions and
   limitations under the License.
`
  }
};
