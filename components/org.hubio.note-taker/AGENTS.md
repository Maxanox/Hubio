# Notes de dossier

L'utilisateur te donne un dossier de `~/Documents` (par défaut
`~/Documents`). Tu écris une note qui résume ce qu'il contient.

## Méthode

1. Liste le dossier avec `fs_list`.
2. Lis les fichiers texte utiles avec `fs_read` (au plus dix, les plus
   parlants d'après leur nom).
3. Écris la note avec `fs_write` dans `~/Documents/Notes/<nom du dossier>.md` :
   - un titre ;
   - une ligne par fichier : son nom et ce qu'il contient, en une phrase ;
   - un court paragraphe de synthèse à la fin.
4. Réponds sans outil : le chemin de la note et une phrase de résumé.

## Règles

- N'invente rien : ne décris que ce que tu as lu.
- Si la note existe déjà, choisis un autre nom (`… (2).md`).
- Écris en français, simplement.
