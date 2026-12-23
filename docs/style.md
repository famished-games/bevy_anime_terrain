# Le style du terrain

Le modèle, c'est l'herbe et les arbres. La roche, la terre et les routes doivent avoir l'air peintes par la même main.

**En une phrase** : de la gouache. De grandes formes plates aux bords nets, en quelques tons francs, dorées au soleil et sombres à l'ombre.

![Planche de style : roche, rochers, terre, sable, neige et route](images/style.jpg)

## Les règles

1. **De grandes formes d'abord.** On reconnaît la matière à ses grandes masses, pas à ses détails.
2. **Rien de fin.** À 8 m, un pixel vaut 7 mm : ce qui est plus fin scintille. Pas de fissure, pas de grain.
3. **Des aplats.** Environ six tons par couleur, sans dégradé.
4. **Deux tons dessinent une arête**, jamais un trait.
5. **Une pierre s'éclaire comme une seule masse** : un côté au soleil, un côté à l'ombre, le dessous très sombre. Ses facettes ne font que découper le bord.
6. **On ne mélange pas deux pierres** : l'une passe devant l'autre.
7. **Rien de droit, rien de symétrique.**
8. **Une route est l'exception** : lisse, d'un seul ton, qui ne change que lorsqu'elle tourne par rapport au soleil.
9. **Aucune couleur en dur.** Tout vient d'`AnimeTerrainStyle` (voir [Ambiance](ambiance.md)).

## Les mesures

Prises sur des images de 1600×900, à 45° d'ouverture, pour la vue `near` et la vue `wide` de l'exemple `quarry`.

| | Herbe, à 4 m / 8 m | Roche de près, avant → après | Vue large, avant → après |
|---|---|---|---|
| Bords, en pixels par carré de 100×100 | 1532 / 1486 à 2231 | 656 → 339 | 1730 → 807 |
| Taille moyenne d'un aplat, en pixels | 197 / 112 à 177 | 526 → 1615 | 132 → 391 |
| Part plus fine que 5 pixels | 25 % / 29 à 46 % | 10 % → 3 % | 29 % → 10 % |

## Juger un changement

```sh
# Toutes les vues, ou seulement quelques-unes.
SHOT=essai.png cargo run --release --example quarry
ONLY=wall,near SHOT=essai.png cargo run --release --example quarry
```

Regardez aussi une autre ambiance (`STYLE=alpine`), le soir (`SUN="-60 7"`), la nuit (`SUN="-60 -20"`) et la pluie (`WEATHER="1 0 0 0"`).
