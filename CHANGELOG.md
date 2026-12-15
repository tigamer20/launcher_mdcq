# Notes de version

## v2.0.2-dev (bêta)

### Site admin
- **Thèmes gérés entièrement depuis le site admin** : une seule liste de tous les thèmes dans l'ordre de priorité (glisser-déposer ou flèches ▲▼). Plusieurs thèmes peuvent être activés : les launchers affichent le premier activé de la liste.
- **Thèmes personnalisés** : couleurs d'accent et de fond, jusqu'à 8 effets (neige, pétales, feuilles, confettis, œufs, étoiles, lucioles, chauves-souris, braises, guirlande, brume, soleil, lune, aurore) avec quantité, taille, vitesse, vent, direction, rotation et opacité, tes propres images et des emojis, avec un aperçu en direct. « Dupliquer » part du look d'un thème intégré.

### Launcher
- Les thèmes sont maintenant choisis par l'équipe sur le site admin. Dans Paramètres, un seul interrupteur « Effets visuels » permet de les désactiver.
- Les thèmes personnalisés du site admin s'affichent dans le launcher.
- Les boutons réagissent maintenant au survol de la souris.

## v2.0.1-dev (bêta)

### Site admin
- **Thèmes spéciaux** : nouveaux interrupteurs dans le Tableau de bord pour activer ou désactiver chaque thème des launchers (Hiver, Noël, Pâques, Printemps, Été, Automne, Halloween). Chaque changement s'enregistre tout de suite et les launchers l'appliquent à leur prochaine actualisation, sans redémarrer. Nouvelle permission « Thèmes spéciaux » pour les comptes.

### Launcher
- **6 nouveaux thèmes** en plus de l'Hiver : Noël (neige douce, guirlande lumineuse, étoiles dorées), Pâques (confettis pastel, œufs décorés), Printemps (pétales de cerisier), Été (soleil, rayons, lucioles), Automne (feuilles d'érable au vent) et Halloween (chauves-souris, brume, lune).
- Nouveau choix **« Thème spécial »** dans Paramètres : « Automatique » (le thème activé par l'équipe), un des thèmes activés, ou « Aucun ». Les effets de l'Hiver restent réglables quand l'Hiver est affiché, et la quantité d'effets s'applique à tous les thèmes.
- Les thèmes s'arrêtent pendant que tu joues et ralentissent si ton ordinateur demande moins d'animations.
- Correction : « Revenir à Electron » réinstallait le nouveau launcher au lieu d'Electron sous Windows.

## v1.5.1

### Launcher
- **Le nouveau launcher arrive bientôt** : une petite bannière l'annonce. Elle se ferme d'un clic et ne revient plus.
- Test de compatibilité silencieux : en arrière-plan, au plus une fois par jour, le launcher vérifie que le nouveau launcher pourra démarrer sur ton PC. Rien n'est remplacé et ça ne ralentit pas tes parties.
- Quand la version 2.0 officielle sortira, le passage au nouveau launcher se fera en une seule ouverture, sans rien réinstaller (compte, réglages et modpack gardés, retour arrière automatique en cas de problème).
- Statistiques du launcher envoyées au site admin (démarrage, lancement du jeu, test de compatibilité, transfert, erreurs), avec ton nom Minecraft si tu es connecté, pour repérer les problèmes plus vite. Aucune adresse IP n'est gardée.

### Site admin
- **Nouveau site admin** refait au complet, au look du nouveau launcher : pensé pour le téléphone (barre de navigation en bas, menu coulissant), tableaux en cartes sur petit écran, confirmations et messages plus clairs, états de chargement et d'erreur avec « Réessayer ».
- Nouvel onglet **Launcher** : launchers actifs (24 h, 7 jours, 30 jours), versions (Electron ou nouveau launcher, officiel ou bêta), systèmes, résultats du test de compatibilité avec les joueurs touchés, progression du transfert vers le nouveau launcher, activité par jour, erreurs fréquentes, durées moyennes et liste des installations.
- Bouton « Copier » pour la clé bêta et compteur des photos en attente dans le menu.

## v2.0.0-dev (bêta)

### Launcher
- **Nouveau launcher réécrit de zéro en Rust** : plus rapide et plus léger. La mise à jour se fait toute seule à la prochaine ouverture, sans rien réinstaller (compte, réglages et modpack sont gardés).
- **Nouveau look** : une photo de la communauté en plein écran à l'accueil, un seul grand bouton qui s'adapte (installer, mettre à jour, jouer), et les onglets Nouvelles, Photos et Moi.
- **Animation de bienvenue** à la première ouverture : le harfang des neiges fait renaître le launcher, puis tu choisis « Faire le tour des nouveautés » ou « Non merci ».
- Visite guidée des nouveautés, rejouable dans l'onglet Moi.
- Section développeur : rejouer l'animation et bouton « Revenir à Electron ».

## v1.5.0

### Launcher
- Pendant que tu joues sur le serveur, le launcher envoie tes morts et tes progrès au site admin (onglet Stats). Rien n'est envoyé en solo ou sur un autre serveur.

### Site admin
- Nouvel onglet **Stats** : temps de jeu de chaque joueur (compté toutes les minutes, même sans le launcher), sessions, dernière fois en ligne, morts et cause la plus fréquente, progrès, record de joueurs en ligne, et les dernières morts et progrès. Sans mod et sans l'agent. Bouton « Remettre à zéro ».

## v1.4.1

### Launcher
- Style spécial hiver : la neige ne s'accumule plus sur le titre « All the Mods ».

## v1.4.0 · WinterCraft

### Launcher
- **Style spécial hiver** : ciel de nuit avec aurore boréale, neige qui tombe et s'accumule sur les nouvelles, le titre (en suivant la forme des lettres), le bouton JOUER et le sol, sans dépasser des cases.
- **Vraie physique de la neige** : la souris pousse et creuse la neige dans toutes les directions, les flocons rebondissent dessus, la neige glisse et déborde des bords.
- Bouton JOUER en glace qui craque au clic, givre dans les coins, tuques sur les joueurs en ligne.
- **Flocons dorés** : attrapes-en 5 pour débloquer la palette Aurore.
- Dans Paramètres → Style du launcher : style de base ou style spécial hiver, chaque effet activable, et la quantité de neige. La neige s'arrête pendant que le jeu tourne.
- **Joueurs en ligne** : sous « En ligne · X/Y joueurs », le launcher affiche qui est en jeu, avec sa tête Minecraft.
- Le fond « Fond actuel » s'appelle maintenant **Gradient de couleur**, et les couleurs du launcher sont cachées quand le carrousel de photos est affiché.
- Paramètres plus épurés.
- Bêta : bouton **Revenir à la version publique** dans la section développeur.

## v1.4.1-dev (bêta)

### Launcher
- Style spécial hiver : la neige ne dépasse plus des cartes et des boutons, et elle suit leurs coins arrondis.

## v1.4.0-dev (bêta)

### Launcher
- **Style spécial hiver** : ciel de nuit avec aurore boréale, neige qui tombe et s'accumule sur les nouvelles, le titre (en suivant la forme des lettres), le bouton JOUER et le sol.
- **Vraie physique de la neige** : la souris pousse et creuse la neige dans toutes les directions, les flocons rebondissent dessus, la neige glisse et déborde des bords.
- Bouton JOUER en glace qui craque au clic, givre dans les coins, tuques sur les joueurs en ligne.
- **Flocons dorés** : attrapes-en 5 pour débloquer la palette Aurore.
- Dans Paramètres → Style du launcher : style de base ou style spécial hiver, chaque effet activable, et la quantité de neige. La neige s'arrête pendant que le jeu tourne.

## v1.3.4-dev (bêta)

### Launcher
- Paramètres et section développeur plus épurés : les textes qui expliquaient les boutons sont retirés.

## v1.3.3-dev (bêta)

### Launcher
- **Revenir à la version publique** : sur une version bêta, la section développeur (Ctrl+Maj+D) affiche un bouton qui désactive la bêta, redémarre le launcher et réinstalle la dernière version publique.
- Le fond « Fond actuel » s'appelle maintenant **Gradient de couleur**. Quand le carrousel de photos est affiché, les couleurs du launcher sont cachées dans les Paramètres.

## v1.3.2-dev (bêta)

### Launcher
- **Joueurs en ligne** : sous « En ligne · X/Y joueurs », le launcher affiche qui est en jeu, avec sa tête Minecraft. La liste se met à jour toutes les 10 secondes (12 noms maximum, les autres sont comptés en « + N autres »).

## v1.3.1

### Launcher
- Le **carrousel de photos** est maintenant le fond par défaut. Si tu préfères l'ancien fond : Paramètres → Fond du launcher → « Fond actuel ». Ton choix est gardé.

## v1.3.0 · My sweat sweat Minecraft

### Launcher
- **Carrousel de photos** : dans Paramètres → Fond du launcher, choisis entre le fond actuel et un carrousel des photos du serveur. Les photos changent toutes les 9 secondes.
- **Proposer une photo** : envoie une de tes captures d'écran. Elle apparaît dans le carrousel une fois acceptée par un admin.

### Site admin
- Nouvel onglet **Photos** : glisser-déposer des photos, les afficher ou les cacher, changer leur ordre, les supprimer. Les photos proposées par les joueurs arrivent dans « Demandes des joueurs », à approuver ou refuser. Nouvelle permission « Photos du launcher » dans Comptes.

## v1.2.0

### Launcher
- **Live / enregistrement** : quand quelqu'un est en live ou enregistre sur le serveur, le launcher l'affiche avec une bande rouge en haut de la fenêtre (EN DIRECT ou ENREGISTREMENT) et le nom de la personne. Une fenêtre d'avertissement s'ouvre aussi, une seule fois par live, pour rappeler de faire attention à ce qu'on dit et fait en jeu. « Détails » la rouvre.

### Site admin
- Nouvelle carte **Live / enregistrement** dans le tableau de bord : type (live ou enregistrement), nom affiché, message optionnel. Elle a sa propre permission dans l'onglet Comptes. Si la console est configurée, les joueurs déjà en jeu sont aussi prévenus dans le chat.
- **Agent du serveur sans port à ouvrir** : avec `CLOUDFLARE_TUNNEL=1` et `WEBSITE_URL=...` dans `start-agent.bat`, l'agent lance lui-même un tunnel Cloudflare gratuit et envoie sa nouvelle adresse au site à chaque démarrage. Plus besoin de toucher à `AGENT_URL` sur Render.
