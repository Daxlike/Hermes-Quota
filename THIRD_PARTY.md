# Éléments tiers

## Logos des fournisseurs (macOS)

Les tracés des logos Claude, OpenAI, Mistral AI et Google Gemini viennent de
[Simple Icons](https://simpleicons.org), sous licence
[CC0 1.0](https://github.com/simple-icons/simple-icons/blob/develop/LICENSE.md).
Les marques restent la propriété de leurs détenteurs ; elles servent uniquement
à identifier le service dont le quota est affiché. Ce projet n'est affilié à
aucun de ces fournisseurs.

## Icône Hermes (macOS)

`macos/Resources/hermes-light.png` et `macos/Resources/hermes-dark.png` sont des
réductions de l'icône de Hermes Desktop, tirée du dépôt
[NousResearch/hermes-agent](https://github.com/NousResearch/hermes-agent),
distribué sous la licence suivante :

```
MIT License

Copyright (c) 2025 Nous Research

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.

---

Third-Party Credentials and Fork Notice

Open-source forks and redistributions of Hermes Agent need their own Google
Cloud OAuth client and must not reuse Nous Research's Google Cloud OAuth Client
ID. A fork's or redistribution's own OAuth client will not get Connect with
Gemini access unless it is approved by Google. The MIT License above applies to
the software source code and does not grant permission to reuse Nous Research's
registered client credentials.
```

Ce projet n'est pas un produit de Nous Research.

## Dépendances Rust (Windows)

`serde_json`, `sha2`, `base64`, `getrandom`, `windows-sys` et `ureq` (liste
complète et versions dans `windows/Cargo.lock`), sous licences MIT et/ou
Apache-2.0.
