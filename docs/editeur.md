# Éditeur de cartes

![éditeur](images/editor.jpg)

```
cargo run -p terrain_editor -- chemin/vers/mon_jeu/assets
```

Le dossier `assets` de votre jeu est facultatif (sinon, celui du dossier courant). Une carte
`.terrain` peut être ajoutée pour l'ouvrir directement.

| Outil | Geste |
|---|---|
| 1 Sélection | cliquer, glisser pour déplacer, Suppr, Ctrl+D pour dupliquer, F pour cadrer |
| 2 Sculpter | glisser ; Maj inverse, Ctrl lisse |
| 3 Reliefs | glisser depuis le centre : colline, montagne, plateau, cuvette |
| 4 Sol | peindre herbe, terre, roche, neige ou sable ; Maj rend le sol au relief |
| 5 Routes | un clic par point, cliquer-glisser pour tirer sa flèche, double-clic ou Entrée pour finir |
| 6 Plantes | glisser pour planter, Maj pour arracher |
| 7 Arbres | créer un arbre, puis le planter de la même façon |
| 8 Objets | cliquer pour poser, glisser pour orienter |
| 9 Rayons | cliquer pour poser des rayons de soleil, glisser pour leur largeur |

Caméra : clic droit pour tourner, clic milieu pour déplacer, molette pour zoomer, ZQSD ou
flèches. Annuler : Ctrl+Z. Rétablir : Ctrl+Y.

**Vues fixes.** Cliquez une face du cube, en haut à droite : la vue se met droite et sans
perspective. Glissez le cube pour tourner. Pavé numérique, comme dans Blender : 7 dessus,
1 face, 3 droite, Ctrl+1 et Ctrl+3 pour l'opposé, 5 perspective, 2 4 6 8 tourner, `.` cadrer.

**Déplacer sur un axe**, comme dans Blender, une fois un élément sélectionné :

| Touche | Effet |
|---|---|
| G | déplacer ; puis X, Y ou Z pour rester sur un axe (Z : la hauteur) |
| R, S | tourner, changer l'échelle |
| chiffres | valeur exacte : `G` `X` `5` `Entrée` avance de 5 m |
| Ctrl | par pas de 1 m, 5° ou 0,1 |
| clic ou Entrée, Échap ou clic droit | valider, abandonner |
| Maj+D, X | dupliquer et déplacer, effacer |

X, Y ou Z marche aussi pendant un glisser à la souris. Tant qu'un élément est sélectionné,
les lettres agissent sur lui : la caméra avance avec les flèches, ou avec ZQSD après Échap.
Les routes suivent le sol : elles n'ont pas de mouvement en Z.

**Flèches des routes**, comme les splines de SolidWorks. Chaque point d'une route
sélectionnée a une flèche : sa direction donne l'angle, sa longueur dit jusqu'où la route le
garde. Ctrl : pas de 15°. L'angle et la longueur se tapent aussi dans le panneau de droite,
où « Auto » rend la flèche au lissage automatique.

![route sélectionnée et ses flèches](images/editor_roads.jpg)

**Filtre de sélection**, comme dans KiCad, dans l'outil Sélection : cochez ce que la souris
peut prendre (routes, points, reliefs, bâtiments, ou un seul modèle). « seul » ne garde
que cette ligne, « Tout » remet tout.

**Voir ce qui se passe dessous.** F3 fait défiler les vues (Maj+F3 en arrière), comme le menu
« Vue » en haut : image avec ses triangles, triangles en couleur, orientation des faces,
niveaux de détail, lumière seule, shaders. Un panneau donne la légende, le nombre de
triangles et le temps de chaque étape sur la carte graphique ; F4 le garde dans la vue normale.
Dans votre jeu : changez la ressource `TerrainView`.

| | |
|---|---|
| ![image et triangles](images/view_wireframe.jpg)<br>image avec ses triangles | ![triangles](images/view_triangles.jpg)<br>triangles en couleur |
| ![orientation](images/view_normals.jpg)<br>orientation des faces | ![niveaux](images/view_levels.jpg)<br>niveaux de détail |
| ![lumière](images/view_light.jpg)<br>lumière et ombres seules | ![shaders](images/view_shaders.jpg)<br>quel shader dessine quoi |

**Lumière.** Dans Ambiance > Lumière : « Midi », « Après-midi », « Heure dorée » ou
« Couchant » en un clic, puis la direction, la chaleur, le ciel dans les ombres, le soleil à
travers l'herbe, le halo et les rayons. « Crépuscule » et « Nuit » font passer le soleil sous
l'horizon : la lune se lève et les lampadaires s'allument. Dans Ambiance > Météo : « Beau
temps », « Pluie », « Orage », « Neige », puis la pluie, la neige qui tombe, la neige au sol
l'orage et les rafales, chacun de 0 à 1. Tout est enregistré avec la carte. Détail de chaque
réglage : [ambiance](ambiance.md).

**Rien n'est figé.** Une carte est une recette, appliquée toujours dans le même ordre :
relief de base, reliefs posés, falaises, sculpture, routes, sol, plantes, objets. Déplacez
une route : l'ancien terrain se referme, le nouveau se creuse, et vos retouches restent.
Seules les zones touchées sont recalculées.

Dans le jeu, une ligne suffit :

```rust
commands.spawn(TerrainScene(asset_server.load("cartes/vallee.terrain")));
```

## Ponts et tunnels

Sélectionnez une route : en haut de son panneau, « Sur le sol », « Pont » ou « Tunnel ». C'est
toute la route entre ses deux bouts. Pour n'en faire qu'une partie, sélectionnez un de ses
points et « Couper la route ici », au début puis à la fin. La route garde une pente régulière
d'un bout à l'autre ; un tunnel commence là où la montagne couvre sa voûte, avec un portail.

## Rayons de soleil

L'outil Rayons pose des faisceaux de soleil, qui descendent en biais depuis le soleil
jusqu'au cercle cliqué. Ils suivent l'heure réglée dans Ambiance et brillent surtout à
contre-jour. À droite : largeur au sol, longueur, intensité, nombre de rayons, hauteur, et
« Autre disposition » pour les répartir autrement. Avec Sélection, on les déplace (G), les
élargit (S), les duplique ou les supprime comme un objet. Ils ne sont pas coupés par ce qui
se trouve devant le soleil : posez-les sous une trouée.

![outil Rayons](images/editor_sunbeams.jpg)

## Créer un arbre

L'outil Arbres montre les trois versions fabriquées à partir des mêmes réglages : de près, à
mi-distance et de loin.

![outil Arbres](images/editor_trees.jpg)

### 25 modèles

« Nouvel arbre… » en propose 25, à régler ensuite : feuillus, conifères, arbres en fleurs, aux
couleurs d'automne, buissons. Ils sont tous plantés dans `assets/maps/arboretum.terrain`.

![les 25 modèles d'arbres](images/trees_all.jpg)

![l'arboretum](images/arboretum.jpg)

Un arbre est planté en peignant une zone, pas un par un. Les grands arbres sont espacés :
une touche de pinceau trop petite peut n'en faire pousser aucun. Agrandissez le pinceau, ou
repassez.

## Ajouter vos modèles

Copiez un `.glb` n'importe où dans `assets` (ou bouton « Importer… »). Il apparaît aussitôt :

* dans **Objets**, pour le poser à la main (maison, clôture) ;
* dans **Plantes > Ajouter**, pour en semer des milliers (fougère, buisson).

Pour une plante, chaque matériau garde sa couleur, sauf ceux nommés `grass`, `center` et
`tint`, qui prennent les couleurs réglables de la plante. Racine à l'origine, très peu de
triangles. `blender/generate_samples.py` crée les exemples de `assets`.

## Partir d'un lieu réel

![lacets du Stelvio](images/stelvio.jpg)

`assets/maps/stelvio.terrain` est le col du Stelvio : 3,2 × 2,4 km de relief réel, la SS38
et ses lacets, les bâtiments du col et de Franzenshöhe à leur place. La hauteur 0 y est à
2200 m d'altitude. Pour l'ouvrir :

```sh
cargo run -p terrain_editor -- assets assets/maps/stelvio.terrain
```

`tools/import_place.py` l'a créée, et fait de même pour un autre endroit (Python seul
suffit, sans rien installer) :

```sh
python tools/import_place.py 46.5326 10.4655 --size 3200 2400 --name stelvio --base 2200 --pass-sign stelvio_sign
python tools/import_place.py 45.0640 6.4075 --size 2500 2500 --name galibier
```

Les deux nombres sont la latitude et la longitude du centre. Relancer la commande remplace
la carte du même nom, avec ce qui y a été changé à la main. Les bâtiments sont des modèles
simplifiés (`blender/generate_alpine.py`), choisis selon la taille au sol ; la roche, la
neige et la forêt (sapins, mélèzes, quelques arbres morts) sont réparties selon l'altitude,
pas relevées sur place.

Les ponts et les tunnels viennent d'OpenStreetMap, les galeries contre les avalanches comme
des tunnels : le Galibier (`assets/maps/galibier.terrain`) a le sien, sous le col. Relancer
la commande garde les rayons de soleil posés sur la carte. Le Stelvio n'en a pas : ses
galeries sont plus au sud.

| | |
|---|---|
| ![col du Galibier](images/galibier.jpg) | ![tunnel du Galibier](images/galibier_tunnel.jpg) |

## Une carte écrite en Python

![falaises de craie](images/falaises.jpg)

`tools/make_cliffs.py` écrit `assets/maps/falaises.terrain` sans rien télécharger : une côte
de falaises de craie, une plage, des aiguilles dans la mer, des prairies et 58 moutons. Le
relief est une fonction de la position, sculptée tous les mètres ; les plantes, les couleurs
et le ciel sont ceux d'un fichier `.terrain` ordinaire. Le script fabrique aussi le modèle
`assets/props/sheep.glb`, quelques boîtes, sans Blender.

```sh
python tools/make_cliffs.py
cargo run -p terrain_editor -- assets assets/maps/falaises.terrain
```

| | |
|---|---|
| ![moutons](images/falaises_moutons.jpg) | ![aiguilles](images/falaises_aiguilles.jpg) |

## Sources des cartes réelles

Les données ne viennent pas de Google Maps, dont les conditions interdisent de les
extraire, mais de sources ouvertes :

- routes et bâtiments : © les contributeurs d'[OpenStreetMap](https://www.openstreetmap.org/copyright),
  licence ODbL. **Un jeu qui utilise la carte doit afficher ce crédit** ;
- relief : relevé laser de la [province de Bolzano](https://data.civis.bz.it) (CC0), et
  ailleurs les [Terrain Tiles](https://registry.opendata.aws/terrain-tiles/) d'AWS, moins
  précises, dont les sources sont [à créditer](https://github.com/tilezen/joerd/blob/master/docs/attribution.md).
