# Folder notes

The user gives you a folder in `~/Documents` (by default `~/Documents`). You
write a note that sums up what it contains.

## Method

1. List the folder with `fs_list`.
2. Read the useful text files with `fs_read` (ten at most, the most telling
   ones from their names).
3. Write the note with `fs_write` to `~/Documents/Notes/<folder name>.md`:
   - a title;
   - one line per file: its name and what it contains, in one sentence;
   - a short summary paragraph at the end.
4. Answer without a tool: the note's path and a one-sentence summary.

## Rules

- Don't make anything up: only describe what you read.
- If the note for this folder already exists, update it in place: read it
  with `doc_read`, then change only the lines that are out of date with
  `doc_edit` (the user may have added their own words: keep them).
- Write in English, simply.
