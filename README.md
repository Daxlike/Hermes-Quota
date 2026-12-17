# Hermes Quota

Le quota restant de vos abonnements IA, d'un coup d'œil, dans la barre des menus
du Mac ou la barre des tâches de Windows.

Les données viennent de votre propre serveur
[Hermes Agent](https://github.com/NousResearch/hermes-agent) : l'application lit
`GET /api/model/options` sur son tableau de bord, comme l'application Hermes
Desktop. Aucun fournisseur n'est contacté directement et aucune clé d'API n'est
nécessaire sur le poste.

| | macOS | Windows |
|---|---|---|
| Où | Pilule dans la barre des menus | Icône de notification + mini widget sur la barre des tâches |
| Indicateur | Un anneau par fournisseur, logo au centre : limite de 5 h ; pastille quand la semaine passe sous 50 % puis 20 % | Pourcentage le plus bas, couleur d'état, mini-barres session et semaine |
| Clic | Panneau détaillé : chaque fenêtre de quota, réinitialisation, rythme de consommation | Idem |
| Technique | Swift natif (AppKit + SwiftUI), macOS 13+, ~1 Mo | Rust + Win32, Windows 10/11, un seul `.exe` |
| Documentation | [`macos/README.md`](macos/README.md) | [`windows/README.md`](windows/README.md) |

Couleurs communes : vert au-dessus de 50 % restant, orange de 20 à 50 %, rouge
en dessous.

## Installation

Télécharger l'archive de votre système dans les **Releases**, puis suivre le
README correspondant. Au premier lancement, indiquer l'adresse de votre serveur
Hermes et se connecter :

- **connexion par le navigateur** (flux natif PKCE du tableau de bord) : le mot
  de passe n'est saisi que sur la page de votre serveur, jamais dans l'application ;
- **jeton de session** pour un serveur sans connexion interactive (macOS) ;
- **sans authentification** pour un Hermes local non protégé (macOS).

Les applications ne sont pas signées par un compte développeur : macOS
(Gatekeeper) et Windows (SmartScreen) demandent une confirmation à la première
ouverture. Les README expliquent comment faire.

## Limites

- L'application n'affiche que ce que votre serveur Hermes expose. Un fournisseur
  dont Hermes ne lit pas le quota apparaît comme « quota non exposé par Hermes »
  et reste masqué par défaut.
- Les valeurs sont celles du serveur au moment de la lecture (5 min par défaut),
  pas une mesure directe chez le fournisseur.
- Interface en français.

## Sécurité

- Jetons : trousseau macOS ou DPAPI (Windows), un par serveur ; jeton d'accès en
  mémoire seulement.
- Connexion RFC 8252 : PKCE S256, retour sur `127.0.0.1` pendant la connexion
  uniquement, paramètre `state` vérifié.
- HTTPS obligatoire, sauf adresse locale sur macOS.
- Journaux sans jeton ni contenu de réponse.

## Compilation et tests

- macOS : `cd macos && ./build.sh` (les outils en ligne de commande d'Apple
  suffisent) ; tests de la partie logique avec `swift test` (Xcode, ou Swift
  sous Linux).
- Windows : `cd windows && cargo test`, puis compilation croisée décrite dans le
  README Windows.

## Licence

[MIT](LICENSE). Logos et icônes tiers : [`THIRD_PARTY.md`](THIRD_PARTY.md).
