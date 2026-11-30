# État synthétique

## Base

| Élément | Valeur |
| --- | --- |
| CraftKit `main` | `8b88798` |
| CraftKit tag bibliothèque | `v0.1.0` |
| Tests CraftKit | 35 |
| RackCraft | `263831e`, `v0.2.3` publiée (workspace infini, AppImage) |
| Agents simultanés max | **5** |
| Modèle agents | `opencode-go/hy4-flash-free` |

## Les 10 apps

| App | `main` | `v0.1.0` | Release | Productisation |
| --- | --- | --- | --- | --- |
| DiagramCraft | `c3722fe` | `f6e8929` | ✅ publiée | Vague A terminée |
| ProjectCraft | `847ec5d` | `00bdd07` | ✅ publiée | Vague A terminée |
| FormCraft | `59f0850` | `79fe16c` | ✅ publiée | Vague A terminée |
| MathCraft | `baa401a` | `1099943` | ✅ publiée | Vague A terminée |
| MasterCraft | `bb09a91` | `bfddbde` | ✅ publiée | Vague A terminée |
| CircuitCraft | `cd71ed6` | `99ef5ae` | ✅ publiée | Vague B terminée |
| GeoCraft | `a169b10` | `dd771be` | ✅ publiée | Vague B terminée |
| MusicCraft | `575052b` | `f4f03ce` | ✅ publiée | Vague B terminée |
| StreamCraft | `a0aca05` | `7ad60b7` | ✅ publiée | Vague B terminée |
| SimCraft | `a76e96d` | `69464f5` | ✅ publiée | Vague B terminée |

Les commits `main` ci-dessus sont ceux **avant** la productisation. Les agents
de vague A vont ajouter de nouveaux commits.

## Releases

- Les **10 releases `v0.1.0`** sont publiées, avec **7 assets** chacune :
  archives Linux/Windows/macOS ARM/Intel, `craft-app.json`, icône,
  `SHA256SUMS.txt`.
- Les 10 passent `craft-release-check github` avec **0 warning**.
- Les 10 `SHA256SUMS.txt` ont été vérifiés après téléchargement.
- Aucun MSI, DMG, AppImage, `.deb` ou `.rpm` signé pour l'instant.

## Productisation

| App | Commit | CI | État |
| --- | --- | --- | --- |
| DiagramCraft | `c3722fe` | ✅ | Livré (v0.2.1) |
| ProjectCraft | `847ec5d` | ✅ | Livré |
| FormCraft | `59f0850` | ✅ | Livré |
| MathCraft | `baa401a` | ✅ | Livré (v0.2.2) |
| MasterCraft | `bb09a91` | ✅ | Livré |
| CircuitCraft | `cd71ed6` | ✅ | Livré (v0.2 fonctionnelle) |
| SimCraft | `a76e96d` | ✅ | Livré (v0.2.1) |
| GeoCraft | `a169b10` | ✅ | Livré (v0.2 fonctionnelle) |
| StreamCraft | `a0aca05` | ✅ | Livré (v0.2 fonctionnelle) |
| MusicCraft | `575052b` | ✅ | Livré (v0.2 fonctionnelle) |

## Releases v0.2.0

Les 10 apps ont reçu le tag `v0.2.0` le 22 novembre 2026. Les dix releases
sont publiées et validées par `craft-release-check` (0 warning, 7 assets).

| App | Commit | Tag | Release |
| --- | --- | --- | --- |
| DiagramCraft | `8f7d284` | `v0.2.0` | ✅ validée |
| ProjectCraft | `1a4f808` | `v0.2.0` | ✅ validée |
| FormCraft | `c6b927e` | `v0.2.0` | ✅ validée |
| MathCraft | `99061bc` | `v0.2.0` | ✅ validée |
| MasterCraft | `dd43c55` | `v0.2.0` | ✅ validée |
| CircuitCraft | `02e8a88` | `v0.2.0` | ✅ validée |
| GeoCraft | `ab09978` | `v0.2.0` | ✅ validée |
| StreamCraft | `da7415f` | `v0.2.0` | ✅ validée |
| SimCraft | `07e56a1` | `v0.2.0` | ✅ validée |
| MusicCraft | `575052b` | `v0.2.0` | ✅ validée |

## Correctifs v0.2.1

L'audit E2E sur les binaires publiés a trouvé trois défauts réels :

| App | Correctif | Tag | Release |
| --- | --- | --- | --- |
| DiagramCraft | `1fdab24` | `v0.2.1` (`c3722fe`) | ✅ validée, 7 assets |
| SimCraft | `976db22` | `v0.2.1` (`a76e96d`) | ✅ validée, 7 assets |
| MathCraft | `a0c5252` | `v0.2.1` (`67adb8d`) | ✅ validée |
| MathCraft | `d9c447b` | `v0.2.2` (`baa401a`) | ✅ validée |
| StreamCraft | `7154ca0` | `v0.2.2` (`7154ca0`) | ✅ validée, 138 frames/4,6 s |

Détail et couverture : `E2E.md`.

## Launcher

- **Craft Unofficial Launcher** : lit `craft-app.json`, chemin validé.
  PR d’index communautaire : [#9](https://github.com/YalKouassi/craft-unofficial-launcher/pull/9)
  (10 apps, en revue par le mainteneur).
- **ArtCraft Launcher officiel** : ne lit pas encore `craft-app.json` (#989) ;
  les apps communautaires approuvées passent par revue + catalogue + paquets
  signés.
- Pas de certificats Apple/Windows disponibles.

## Rate limit

- Aucune limite de concurrence publiée.
- Quota journalier de requêtes non exposé.
- 5 agents simultanés = marge de sécurité.
- ~775 steps Hy4 constatés lors du dernier contrôle, 15 sous-agents, aucun 429.
- Ne pas lancer de 6e agent sans test contrôlé.

## Disque

Au dernier contrôle : ~2,3 Go libres sur `/tmp`, `debug/` ~6 Go.
Les builds complets peuvent remplir le disque et provoquer des `SIGBUS` du
linker. Nettoyer les `debug/build/<app>` des apps terminées avant une vague.
