// Sous Servo, de deux SVG identiques un seul s'affiche : chaque icône porte
// un numéro unique (`data-n`). Le compteur vit ici, sans dépendance, pour
// que tout composant le prenne sans import circulaire.
let numero = 0;
/** Un numéro neuf pour un SVG. */
export const n = () => ++numero;
