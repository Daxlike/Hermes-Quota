# Hermes Quota Bar (macOS)

Pilule dans la barre des menus du Mac qui montre d'un coup d'œil le quota des
abonnements IA vus par un serveur [Hermes Agent](https://github.com/NousResearch/hermes-agent).
Même source que la version Windows : `GET /api/model/options` du tableau de bord Hermes.

- **Un anneau par fournisseur**, avec son logo au centre. L'anneau montre la
  **limite de 5 h** : vert au-dessus de 50 %, orange de 20 à 50 %, rouge en dessous.
- **Pastille en haut à droite** quand la **limite de la semaine** passe sous 50 %
  (orange) puis sous 20 % (rouge). L'anneau est découpé autour, il ne la touche pas.
  Seuil réglable : sous 50 %, sous 20 % ou jamais.
- **Clic gauche** : le panneau détaillé (session, semaine, réinitialisation, rythme).
- **Clic droit** : Actualiser, Ouvrir Hermes, Se reconnecter, Réglages, Quitter.
- `?` dans la pilule : rien à afficher encore. `!` : à reconnecter.

Application native Swift (AppKit + SwiftUI), sans dépendance, environ 1 à 2 Mo.

## Installation depuis une version publiée

1. Télécharger `HermesQuotaBar-<version>-mac.zip` dans les *Releases* du dépôt
   (puce Apple et Intel, macOS 13 ou plus) ;
2. décompresser et glisser `HermesQuotaBar.app` dans **Applications** ;
3. l'ouvrir. L'application n'est pas signée par un compte développeur Apple :
   macOS la bloque la première fois. Ouvrir **Réglages Système >
   Confidentialité et sécurité**, en bas : **Ouvrir quand même**, puis confirmer.
   Équivalent dans le Terminal :
   `xattr -dr com.apple.quarantine /Applications/HermesQuotaBar.app`.

## Compilation sur son Mac

Prérequis, une seule fois : les outils de développement Apple (Xcode n'est pas
nécessaire).

```
xcode-select --install
```

Puis, depuis le dépôt :

```
cd macos
./build.sh --install
```

L'application est copiée dans `/Applications` (ou `~/Applications`) et lancée.
Compilée sur le Mac, elle n'est pas bloquée par Gatekeeper.

Au premier lancement, la fenêtre **Réglages** s'ouvre :

1. saisir l'adresse du Hermes (ex. `https://hermes.example.com`), puis **Vérifier** :
   l'application lit `/api/status` et détecte le mode de connexion du serveur ;
2. **Se connecter** :
   - *Connexion par le navigateur* : la page de connexion Hermes s'ouvre, se
     connecter normalement ; l'onglet indique ensuite qu'il peut être fermé ;
   - *Jeton de session* : coller le jeton fourni par l'administrateur du serveur ;
   - *Aucune authentification* (Hermes local non protégé) : rien à faire.

Mise à jour : nouvelle version publiée, ou `git pull` puis `./build.sh --install`.

## Fabriquer l'archive à partager

```
./build.sh --zip
```

crée `dist/HermesQuotaBar-<version>-mac.zip`, compilé pour puce Apple **et** Intel.
Chaque installation garde son propre serveur et ses propres jetons : rien de la
configuration locale n'est dans l'archive.

## Réglages

- **Serveur Hermes** : adresse, vérification, connexion, déconnexion.
  `https://` partout ; `http://` accepté seulement pour une adresse locale
  (ce Mac, réseau privé, `.local`, Tailscale), sinon le jeton circulerait en clair.
- **Fournisseurs affichés** : un interrupteur par fournisseur vu par Hermes. Par
  défaut, seuls ceux qui exposent un quota sont affichés ; le choix manuel prime.
- **Affichage** : pourcentages restants ou consommés (les couleurs restent
  calculées sur le restant) ; seuil de la pastille semaine.
- **Général** : rythme d'actualisation (1 à 120 min, 5 par défaut), lancement à
  l'ouverture de session, version, journal.

Fichier : `~/Library/Application Support/HermesQuotaBar/config.json` (aucun secret).

## Sécurité

- Le mot de passe Hermes n'est saisi que dans le navigateur, sur la page du serveur.
- Flux natif RFC 8252 du tableau de bord Hermes : PKCE S256, retour sur
  `http://127.0.0.1:<port>/callback`, écoute sur la boucle locale seulement et
  seulement pendant la connexion (5 min au plus).
- Jeton de renouvellement ou jeton de session : **trousseau macOS**, un élément par
  serveur. Après une mise à jour, macOS peut demander une fois l'accès au trousseau
  (nouvelle signature ad hoc) : répondre **Toujours autoriser**.
- Jeton d'accès : en mémoire seulement. Aucune redirection HTTP suivie, aucun cookie.
- Journal `~/Library/Logs/HermesQuotaBar.log` : états et codes, jamais de jeton ni
  de contenu de réponse ; remis à zéro au-delà de 200 Ko.

## Désinstallation

1. Clic droit sur la pilule > **Quitter** ;
2. supprimer `HermesQuotaBar.app` des Applications ;
3. supprimer `~/Library/Application Support/HermesQuotaBar` et
   `~/Library/Logs/HermesQuotaBar.log` ;
4. dans **Trousseaux d'accès**, supprimer les éléments « Hermes Quota Bar ».

## Développement

- `Sources/QuotaCore` : logique pure (lecture du JSON, rythme, textes, PKCE,
  validation d'adresse, tracés SVG, modèle de la pilule et du panneau). Compile
  aussi sous Linux.
- `Sources/HermesQuotaBar` : AppKit et SwiftUI (barre des menus, panneau,
  réglages, trousseau, réseau, boucle locale).
- Tests : `swift test` (sous Linux avec la chaîne Swift officielle, ou sur un Mac
  avec Xcode installé).

Logos et icônes : voir [`THIRD_PARTY.md`](../THIRD_PARTY.md).
