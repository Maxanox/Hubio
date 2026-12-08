//! Le curseur dessiné par le compositeur quand l'app n'en fournit pas (mode
//! `drm` : il n'y a pas de bureau pour le dessiner à notre place).

/// Flèche classique : `#` contour noir, `.` intérieur blanc, espace transparent.
const ARROW: [&str; 19] = [
    "#           ",
    "##          ",
    "#.#         ",
    "#..#        ",
    "#...#       ",
    "#....#      ",
    "#.....#     ",
    "#......#    ",
    "#.......#   ",
    "#........#  ",
    "#.........# ",
    "#......#####",
    "#...#..#    ",
    "#..##..#    ",
    "#.#  #..#   ",
    "##   #..#   ",
    "#     #..#  ",
    "      #..#  ",
    "       ##   ",
];

/// Agrandissement de la flèche (lisible sur un écran 1080p).
pub const SCALE: usize = 2;
pub const WIDTH: usize = 12 * SCALE;
pub const HEIGHT: usize = ARROW.len() * SCALE;

/// Les pixels de la flèche au format ARGB8888 (octets B, G, R, A en mémoire).
pub fn arrow_argb8888() -> Vec<u8> {
    let mut pixels = Vec::with_capacity(WIDTH * HEIGHT * 4);
    for row in ARROW {
        let row: Vec<char> = row.chars().collect();
        for _ in 0..SCALE {
            for &c in &row {
                let px: [u8; 4] = match c {
                    '#' => [0, 0, 0, 255],
                    '.' => [255, 255, 255, 255],
                    _ => [0, 0, 0, 0],
                };
                for _ in 0..SCALE {
                    pixels.extend_from_slice(&px);
                }
            }
        }
    }
    pixels
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn la_fleche_a_la_bonne_taille() {
        assert!(ARROW.iter().all(|row| row.chars().count() == 12));
        assert_eq!(arrow_argb8888().len(), WIDTH * HEIGHT * 4);
    }

    #[test]
    fn la_pointe_est_en_haut_a_gauche() {
        let pixels = arrow_argb8888();
        assert_eq!(&pixels[0..4], &[0, 0, 0, 255]); // noir opaque
        let last = pixels.len() - 4;
        assert_eq!(pixels[last + 3], 0); // coin bas droit transparent
    }
}
