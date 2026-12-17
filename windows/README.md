# Hermes Quota Tray (Windows) 2.3.0

Petite icône dans la zone de notification de Windows 11 qui montre d'un coup
d'œil le quota **restant** des fournisseurs IA vus par le backend Hermes, plus
un mini widget posé sur la barre des tâches.

L'outil interroge `GET /api/model/options` du tableau de bord du serveur Hermes
dont vous indiquez l'adresse (aucun serveur par défaut). La connexion se fait dans le
navigateur par défaut (flux natif RFC 8252). Aucun mot de passe n'est saisi dans
l'outil et aucun mot de passe n'est stocké : seul un jeton de rafraîchissement
chiffré par Windows (DPAPI) est conservé.

Écrit en Rust avec l'API Win32 : un seul exécutable autonome (aucun runtime à
installer, aucune console).

## Installation

1. Extraire le ZIP où vous voulez, puis lancer `HermesQuotaTray.exe`. L'outil se
   copie tout seul dans `%LOCALAPPDATA%\Programs\HermesQuotaTray\` et s'y relance :
   le dossier extrait du ZIP n'est plus verrouillé et peut être supprimé.
2. Au premier lancement, une petite fenêtre demande l'adresse du serveur Hermes
   (https obligatoire) ; validez avec OK. Un onglet s'ouvre dans le navigateur :
   connectez-vous normalement. La page de retour confirme la connexion, l'onglet
   peut être fermé.
3. Clic droit sur l'icône, cocher **Lancer au démarrage de Windows** si l'outil
   doit démarrer avec la session. La valeur de registre pointe toujours vers
   l'emplacement d'installation.

Une seule instance tourne à la fois (mutex `Local\HermesQuotaTray`) : relancer
l'exe ne crée pas de doublon. Si la copie d'installation échoue (droits,
antivirus), l'outil continue depuis l'emplacement courant et l'écrit dans
`log.txt` ; l'installation sera retentée au prochain lancement.

### Mise à jour

1. Quitter l'ancienne version (clic droit sur l'icône, **Quitter**).
2. Lancer le nouvel exe depuis le ZIP extrait : il remplace la copie installée
   et se relance depuis `%LOCALAPPDATA%\Programs\HermesQuotaTray\`.
3. Le dossier extrait peut ensuite être supprimé ; les réglages et la connexion
   sont conservés dans `%APPDATA%\HermesQuotaTray\`.

### Avertissement SmartScreen

L'exécutable n'est pas signé. Au premier lancement, Windows peut afficher
« Windows a protégé votre PC ». Cliquez sur **Informations complémentaires**
puis **Exécuter quand même**. Le fichier peut aussi être débloqué à l'avance :
clic droit, Propriétés, cocher **Débloquer**, OK.

## Ce que l'icône affiche

L'icône montre le pourcentage le plus bas parmi les fenêtres de quota de portée
« compte » de tous les fournisseurs affichés (restant par défaut, consommé si le
mode d'affichage est réglé sur Consommé) :

- vert au-dessus de 50 % restant ;
- orange entre 20 % et 50 % ;
- rouge en dessous de 20 % ;
- gris avec `?` quand aucune donnée n'est disponible ;
- gris avec `!` quand la session est absente ou expirée.

L'infobulle donne le détail par fournisseur, par exemple
`Claude 93%/0% | ChatGPT / Codex 47%/40%` (127 caractères au maximum, comme le
champ `szTip` de Windows).

## Panneau détaillé (clic gauche)

Un clic gauche sur l'icône ou sur le widget ouvre une carte arrondie prérendue :
un titre, chaque fournisseur avec sa pastille d'initiale, une ligne par fenêtre
de quota (libellé à gauche, pourcentage à droite), une barre colorée, puis la
date de réinitialisation au format absolu (« Réinitialisation le 18/11 à
04:10 », heure locale). Quand le rythme actuel prédit un épuisement **avant** la
réinitialisation, la mention orange « · épuisé dans ~3 h » s'ajoute à la ligne de
date ; sinon rien n'est affiché. Le pied indique « Mis à jour à HH:mm · v2.3.0 ».

La fenêtre est transparente hors de la carte (coins antialiasés, sans ombre) et
suit le thème clair ou sombre de Windows (valeur `SystemUsesLightTheme`). Si la
composition en couches échoue, l'outil revient au rendu opaque classique. Le
panneau se ferme dès qu'il perd le focus, avec Échap, ou en cliquant à nouveau
sur l'icône ; la molette fait défiler si le contenu dépasse la hauteur de
l'écran.

## Menu du clic droit

La première ligne, `Hermes Quota Tray 2.3.0`, est en gras et non cliquable.

- **Actualiser** : relit les quotas immédiatement ;
- **Ouvrir Hermes** : ouvre le dashboard dans le navigateur ;
- **Serveur Hermes…** : change l'adresse du serveur (https obligatoire,
  validation avec message d'erreur clair). Changer d'adresse efface le jeton
  enregistre, qui appartient a l'ancien serveur, et demande une reconnexion ;
- **Se reconnecter** : relance la connexion dans le navigateur ;
- **Fournisseurs affichés** : une case par fournisseur connu ;
- **Afficher** : `Restant` (défaut) ou `Consommé` ;
- **Afficher le widget dans la barre des tâches** ;
- **Rattacher le widget à la barre** (coché par défaut) ;
- **Réinitialiser la position du widget** ;
- **Lancer au démarrage de Windows** ;
- **Quitter**.

### Fournisseurs affichés

Par défaut, seuls les fournisseurs qui exposent des données de quota sont
affichés. Un fournisseur authentifié mais sans quota (par exemple Nous Portal)
n'apparaît ni dans l'icône, ni dans le panneau, ni dans le widget, et ne tire pas
le minimum vers le bas.

Le sous-menu permet de cocher ou décocher chaque fournisseur connu. Les choix
sont enregistrés dans `config.json` sous deux clés :

- `ShownProviders` : slugs explicitement affichés, même sans données de quota
  (ils apparaissent alors avec la mention « quota non exposé par Hermes ») ;
- `HiddenProviders` : slugs explicitement masqués.

Une entrée présente dans les deux listes est masquée : le masquage l'emporte.
Sans entrée, la règle par défaut s'applique (affiché si des données existent).
Exemple :

```json
{
  "BaseUrl": "https://hermes.example.com",
  "RefreshMinutes": 5,
  "WidgetEnabled": true,
  "WidgetX": 1420,
  "WidgetAttach": true,
  "DisplayMode": "restant",
  "ShownProviders": [],
  "HiddenProviders": ["ollama-cloud"]
}
```

## Widget de barre des tâches

Un mini widget se pose juste à gauche de la zone de notification. Pour chaque
fournisseur affiché avec des données : son nom court (`Claude`, `Codex`,
`Ollama`), le pourcentage de sa fenêtre la plus contrainte et deux mini-barres
(session et semaine) colorées selon le restant.

- Clic gauche : ouvre le panneau détaillé, comme l'icône.
- Glisser horizontalement : déplace le widget le long de la barre ; la position
  est bornée (jamais sur la zone de notification) et conservée dans `WidgetX`.
- Clic droit : le même menu que l'icône.

Règles de placement : ancrage sur l'union
`TrayNotifyWnd` / `ClockButton` / `TrayClockWClass` /
`TrayShowDesktopButtonWClass` avec un écart de 6 px logiques ; rattachement à
`Shell_TrayWnd` en gardant le style popup (jamais `WS_CHILD`), `WS_EX_LAYERED`
opaque, `SetParent`, puis `HWND_TOP`. Le repère de coordonnées (écran ou client
de la barre) est détecté automatiquement après le rattachement. Toutes les 2
secondes, `WindowFromPoint` vérifie que le widget est bien visible ; deux échecs
consécutifs le font passer en mode « au-dessus de la barre » (TopMost réaffirmé
toutes les 2 s), sans nouvelle tentative de rattachement pendant l'exécution. Le
widget est rattaché à nouveau si l'Explorateur redémarre, et masqué si la barre
n'est pas en bas de l'écran.

## Fichiers et journal

L'exécutable installé vit dans
`%LOCALAPPDATA%\Programs\HermesQuotaTray\HermesQuotaTray.exe` ; tout le reste
(réglages, jeton, journal) vit dans `%APPDATA%\HermesQuotaTray\` :

- `config.json` : réglages ;
- `token.bin` : jeton de rafraîchissement chiffré par DPAPI, pour l'utilisateur
  courant uniquement (déchiffrable seulement sur ce compte Windows) ;
- `log.txt` : journal plafonné à environ 200 Ko (les lignes les plus anciennes
  sont retirées). Il contient les états, les codes d'erreur et les choix de
  placement du widget. Il ne contient jamais de jeton ni de corps de réponse
  HTTP.

## Désinstallation

1. Clic droit sur l'icône, **Quitter**.
2. Décocher **Lancer au démarrage de Windows** avant de quitter si l'outil avait
   été activé (sinon la valeur de registre reste et Windows tentera de lancer un
   fichier absent).
3. Supprimer le dossier `%LOCALAPPDATA%\Programs\HermesQuotaTray\` (l'exe installé).
4. Supprimer le dossier `%APPDATA%\HermesQuotaTray\` pour effacer les réglages et
   le jeton.

## Limites connues

- Les quotas affichés sont ceux que le backend Hermes expose : si un fournisseur
  n'est pas configuré côté serveur, il n'apparaît pas.
- Le rafraîchissement est automatique toutes les `RefreshMinutes` (5 par défaut,
  entre 1 et 120) et peut être forcé par **Actualiser**.
- Réseau ou serveur indisponible (par exemple au démarrage de Windows, avant le
  Wi-Fi) : nouvelles tentatives après 10, 20, 40 puis 60 s, puis retour au rythme
  normal. La page de connexion ne s'ouvre que si Hermes refuse réellement la
  session, jamais pour une simple coupure réseau.
- Le widget n'est prévu que pour une barre des tâches horizontale en bas de
  l'écran principal ; ailleurs il se masque.
- L'estimation de rythme suppose une fenêtre linéaire (session de 5 h, semaine de
  7 jours, mois de 30 jours) : c'est une indication, pas une garantie.
- L'exécutable n'est pas signé (voir SmartScreen plus haut).

## Sécurité

- HTTPS obligatoire : une adresse en clair est refusée.
- Aucun mot de passe stocké. Le flux de connexion est le flux natif RFC 8252 du
  dashboard (PKCE S256, redirection loopback sur `127.0.0.1`, vérification du
  paramètre `state`, délai de 5 minutes).
- La page de retour de connexion est encodée (`HtmlEncode`), servie avec une
  politique de sécurité de contenu stricte et `X-Content-Type-Options: nosniff`.
- Le jeton de rafraîchissement est chiffré par DPAPI en portée CurrentUser.
- Aucune donnée n'est envoyée ailleurs qu'au serveur Hermes configuré.

## Compilation

Crate unique `hermes-quota-tray`, binaire `HermesQuotaTray.exe`, compilé depuis
Linux pour la cible `x86_64-pc-windows-gnullvm` avec
[llvm-mingw](https://github.com/mstorsjo/llvm-mingw) dans le `PATH`
(`x86_64-w64-mingw32-clang` et `llvm-windres`) :

```
rustup target add x86_64-pc-windows-gnullvm
cargo test
cargo build --release --target x86_64-pc-windows-gnullvm
```

Les tests de la partie logique (`src/core`) tournent sur n'importe quel hôte.
L'exécutable produit ne dépend que de DLL système de Windows (user32, gdiplus,
dwmapi, secur32, shell32, ws2_32 et le runtime C universel).
