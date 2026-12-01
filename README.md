# termindows

Maquette interactive d'un terminal **zsh pour Windows** : fenêtre Windows 11 / Windows Terminal, thèmes Catppuccin Mocha (sombre) et Latte (clair), blocs de commandes façon Warp, prompt powerline arrondi, autosuggestions, coloration syntaxique, complétion Tab et palette de commandes.

Grille : toutes les tailles sont des multiples de 4px ; lignes du shell à 20px (Cascadia Code 14/20), chrome en 12/16. Barre d'onglets 40px, onglets 32px, boutons de légende 46px, barre d'état 24px, barre des tâches 48px.

Ouvrir `index.html` dans un navigateur, puis taper `help`.

- `Tab` : complétion (menu si plusieurs choix) · `→` : accepter la suggestion grise
- `↑` / `↓` : historique · `Ctrl+L` : effacer · `Ctrl+C` : annuler la ligne
- Thème : sélecteur Système / Clair / Sombre dans la barre d'état, la palette ou `theme light|dark|system` (choix mémorisé ; « Système » suit le réglage de l'OS)
- `Ctrl+Maj+P` : palette de commandes · `+` ou `Ctrl+Maj+T` : nouvel onglet · double-clic sur la barre : agrandir

Commandes simulées : `ls`, `cd`, `cat`, `tree`, `mkdir`, `touch`, `rm`, `git status|log|branch|add|commit|push`, `fastfetch`, `history`, `which`, `explorer.exe`, `code`, `winget search`, `cargo build`…
