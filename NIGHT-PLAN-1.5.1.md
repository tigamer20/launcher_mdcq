# Plan de nuit (02 h 22, heure du Québec) — 1.5.1 officielle + refonte du site admin

Demandé par le propriétaire le 2026-12-15 : « fais la 1.5.1 en version officielle dès 02h22 en plus de refaire à
100 % le UX et le UI du site admin pour accommoder le nouveau launcher avec des stats du launcher plus avancées.
Programme tout ça pour se faire automatiquement. » Autorisation explicite de publier la **1.5.1 officielle**
(`[off_update] [1.5.1]` sur `main`) **si et seulement si** toutes les vérifications passent.

État de départ : `main` == `rust-launcher` (commit e6461c1, release v2.0.0-dev publiée, assets vérifiés).
Branche de travail : `rust-launcher`, puis push `rust-launcher:main` pour la release. Jamais de force-push.
Lire `AGENTS.md`, `launcher-rs/PLAN.md`, `launcher-rs/PORTING.md`, `src/main/bridge.js` (contrat du pont) d'abord.

## A. Launcher Electron 1.5.1 (officiel, pour tous les joueurs)

But : rendre le passage à la 2.0 officielle plus facile et mesurable, sans jamais migrer avant la 2.0 officielle.

1. **Test de compatibilité silencieux** (`src/main/bridge.js` ou nouveau module) : au plus une fois par jour et par
   version Rust, prendre la plus récente release ≥ 2.0.0 qui a l'asset Rust de la plateforme (pré-version comprise,
   aujourd'hui v2.0.0-dev), télécharger le binaire dans `<userData>/rust-migration/` (vérif SHA-256, téléchargement
   en arrière-plan, abandon silencieux si erreur/lenteur), lancer `--version` (déjà fait par `probeBinary`), **sans
   rien remplacer**. Garder le binaire en cache. Envoyer le résultat au site admin (télémétrie ci-dessous).
2. **Rapport du transfert** : `migrateCore` envoie l'issue (réussi / échec + étape + raison / retour arrière) à la
   télémétrie, en plus de `bridge.log`.
3. **Transfert en une seule ouverture** : si la version qui tourne est < 2.0.0 et qu'une release **officielle**
   (non pré-version) ≥ 2.0.0 avec l'asset Rust existe (ou une pré-version ≥ 2.0.0 si la bêta est activée), migrer
   directement vers le binaire de cette release (réutiliser le cache du point 1 si le SHA-256 correspond), sans
   attendre la mise à jour Electron 2.0. Tant qu'aucune 2.0 officielle n'existe, **aucun joueur officiel ne migre**.
   Garder toutes les protections actuelles (probe, import du compte, swap, retour arrière, verrou, nouvel essai).
4. **Bannière** dans l'UI Electron : « Le nouveau launcher arrive bientôt » (court, fermable, mémorisé dans les
   paramètres), texte en français (Québec).
5. Tests : étendre `tools/test-bridge.js` (choix de la release cible, aucun swap avant une 2.0 officielle, cache,
   rapport). `node tools/test-bridge.js` doit passer.

## B. Télémétrie du launcher (anonyme)

- Endpoint site admin `POST /api/launcher/telemetry` : sans authentification, JSON ≤ 4 Ko, schéma validé
  strictement, limite de débit par IP en mémoire (l'IP n'est jamais stockée), regroupé par jour.
- Champs : `installId` (UUID aléatoire généré par le launcher et gardé dans ses paramètres), `player` (nom Minecraft
  si connecté, facultatif), `launcher` (`electron`|`rust`), `version`, `channel` (`official`|`beta`), `os`,
  `osVersion`, `arch`, `event` (`start`, `probe`, `migration`, `launch`, `error`), détails par événement
  (`probe: ok/raison`, `migration: étape/issue`, durée de démarrage, durée de préparation du jeu, code d'erreur).
- Envoi : Electron 1.5.1 (start, probe, migration, launch, error) **et** Rust 2.0 (même schéma ; le code Rust est
  ajouté maintenant, il sera livré aux testeurs à la prochaine version dev — ne pas publier de dev sans le
  propriétaire). Toujours en arrière-plan, timeout court, jamais bloquant, rien en cas d'échec.
- Stockage : comme les autres données du site (`admin-panel/storage.js`, branche `admin-data`), agrégé (compteurs
  par jour + dernier état par `installId`), purge > 90 jours.

## C. Site admin : refonte UX/UI à 100 %

- Inventorier d'abord **toutes** les fonctions actuelles (`admin-panel/public/index.html`, `admin.js`, `admin.css`,
  `server.js`) : rien ne doit disparaître (connexion, nouvelles, galerie, modpack/éditeur, config, maintenance,
  clés bêta, joueurs, stats des joueurs, statut du serveur, agent, éditeur de fichiers…). Les API utilisées par
  les launchers (Electron **et** Rust) ne changent pas.
- Nouveau design aligné sur le launcher Rust : police Outfit, fond #0b0c0f, surfaces #14161b/#1b1e25/#252933,
  vert #3ddc84, menthe #9fe8bf, ambre #ffb347, rouge #ff5d5d, ciel #7cc4ff ; navigation claire, **pensé mobile**
  (le propriétaire l'utilise sur son téléphone), accessible, états vides/erreurs/chargement soignés.
- Nouvel onglet **Launcher** (stats avancées) : launchers actifs (24 h / 7 j / 30 j), répartition des versions
  (Electron 1.5.x vs Rust 2.x, officiel/bêta), OS et architecture, résultats du test de compatibilité (OK / échecs
  par raison, liste des joueurs concernés), entonnoir du transfert (éligibles → test OK → migrés → retour arrière /
  échec), démarrages et lancements de jeu par jour, erreurs fréquentes, durées moyennes (démarrage, préparation).
  Graphiques en SVG faits à la main (aucune dépendance : le site n'en a aucune).
- Zéro nouvelle dépendance npm. Pas de CDN externe sauf Google Fonts si déjà utilisé.
- Tester en local **sans** le vrai jeton GitHub : `env -u GITHUB_TOKEN GITHUB_API=http://127.0.0.1:9`,
  `ADMIN_PASSWORD=testtest123`, port 8099 (données de test dans le scratchpad `admin-data/`). Captures Playwright
  bureau (1280x800) et téléphone (390x844) de chaque page ; zéro erreur console.
- Attention : Render redéploie le site automatiquement quand `admin-panel/**` change sur `main`.

## D. Publication (seulement si tout passe)

1. Depuis `launcher-rs/` : `cargo check && cargo check --target x86_64-pc-windows-gnu && cargo test`.
2. `node tools/test-bridge.js`, `node --check` sur les fichiers JS modifiés, simulation de
   `tools/release-version.js` (doit donner `v1.5.1 - WinterCraft`, officielle).
3. Revue adversariale du diff (sécurité de l'endpoint public, aucun swap avant 2.0 officielle, compat des API).
4. CHANGELOG : section `## v1.5.1` (Launcher + Site admin), en français (Québec).
5. Commit `[off_update] [1.5.1] Préparation du nouveau launcher et nouveau site admin` avec les notes de version en
   corps, push `rust-launcher` puis `rust-launcher:main`. Surveiller le workflow « Release launcher » jusqu'au vert
   et vérifier les assets de v1.5.1 ; corriger et repousser si un job échoue.
6. **Si une vérification échoue ou qu'un doute sérieux subsiste : ne rien publier**, pousser le travail sur
   `rust-launcher` seulement, et l'expliquer au propriétaire.
7. Résumé final en français pour le propriétaire (ce qui est en ligne, liens, ce qui reste).
