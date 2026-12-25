// What the window's arrangement brings to its pages that 1.x has not: the letters of the looks drawn in
// pixels, and how those pixels look in a page made with the kit (src/lib/kit.ts).
import { bring } from '$lib/frame-look';
import icons from '$lib/kit/icons-in-pixels.json';
import rules from '$lib/kit/pixels.css?raw';
import chakra400 from '../fonts/chakra-petch-400.woff2?url';
import chakra500 from '../fonts/chakra-petch-500.woff2?url';
import chakra600 from '../fonts/chakra-petch-600.woff2?url';
import chakra700 from '../fonts/chakra-petch-700.woff2?url';
import quantico400 from '../fonts/quantico-400.woff2?url';
import quantico700 from '../fonts/quantico-700.woff2?url';
import saira from '../fonts/saira-100-900.woff2?url';

bring({
  fonts: {
    Saira: [[saira, '100 900']],
    'Chakra Petch': [
      [chakra400, '400'],
      [chakra500, '500'],
      [chakra600, '600'],
      [chakra700, '700'],
    ],
    Quantico: [
      [quantico400, '400'],
      [quantico700, '700'],
    ],
  },
  pixels: { rules, icons },
});
