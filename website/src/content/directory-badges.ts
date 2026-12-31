/**
 * Launch and directory badges on the homepage.
 * Add a row here to show another badge. Keep href and image URLs exact.
 * `src` is the dark-theme image. `srcLight` is used when the site is in light theme.
 */
export interface DirectoryBadge {
  id: string;
  href: string;
  alt: string;
  src: string;
  srcLight?: string;
  width: number;
  height: number;
}

export const DIRECTORY_BADGES: readonly DirectoryBadge[] = [
  {
    id: 'startupbase',
    href: 'https://startupbase.io/products/coppice?utm_source=startupbase&utm_medium=badge&utm_campaign=launch-badge-dark',
    alt: 'Launched on StartupBase',
    src: 'https://statics.startupbase.io/site/badges/launched-on-sb-dark.svg',
    srcLight: 'https://statics.startupbase.io/site/badges/launched-on-sb.svg',
    width: 359,
    height: 100,
  },
  {
    id: 'alternativeto',
    href: 'https://alternativeto.net/software/coppice-multi-agent-coding/about/?utm_source=badge&utm_medium=referral',
    alt: 'Coppice | AlternativeTo',
    src: 'https://alternativeto.net/static/badges/badge-compact-dark.svg',
    srcLight: 'https://alternativeto.net/static/badges/badge-compact-light.svg',
    width: 244,
    height: 83,
  },
  {
    id: 'macpip',
    href: 'https://macpip.com/apps/coppice',
    alt: 'Coppice on MacPip',
    src: 'https://macpip.com/badge/coppice.svg?theme=dark',
    srcLight: 'https://macpip.com/badge/coppice.svg?theme=light',
    width: 200,
    height: 58,
  },
  {
    id: 'macbase',
    href: 'https://macbase.app/apps/coppice?ref=badge',
    alt: 'Coppice is featured on MacBase',
    src: 'https://macbase.app/badge/featured-on-macbase-dark.svg',
    srcLight: 'https://macbase.app/badge/featured-on-macbase.svg',
    width: 313,
    height: 100,
  },
  {
    id: 'libhunt',
    href: 'https://www.libhunt.com/r/coppice',
    alt: 'Coppice on LibHunt',
    src: '/assets/badges/listed-on-libhunt-dark.svg',
    srcLight: '/assets/badges/listed-on-libhunt-light.svg',
    width: 168,
    height: 58,
  },
  {
    id: 'g2',
    href: 'https://www.g2.com/products/coppice-coppice/reviews',
    alt: 'Coppice on G2',
    src: '/assets/badges/listed-on-g2-dark.svg',
    srcLight: '/assets/badges/listed-on-g2-light.svg',
    width: 168,
    height: 58,
  },
  {
    id: 'indieneed',
    href: 'https://www.indieneed.com/products/coppice',
    alt: 'Coppice on IndieNeed',
    src: '/assets/badges/listed-on-indieneed-dark.svg',
    srcLight: '/assets/badges/listed-on-indieneed-light.svg',
    width: 168,
    height: 58,
  },
  {
    id: 'opensourcealternative',
    href: 'https://opensourcealternative.to/project/coppice',
    alt: 'Coppice on OpenSourceAlternative.to',
    src: '/assets/badges/listed-on-opensourcealternative-dark.svg',
    srcLight: '/assets/badges/listed-on-opensourcealternative-light.svg',
    width: 316,
    height: 58,
  },
  {
    id: 'saashub',
    href: 'https://www.saashub.com/coppice-app?utm_source=badge&utm_campaign=badge&utm_content=coppice-app&utm_medium=badge',
    alt: 'Coppice on SaaSHub',
    src: '/assets/badges/saashub-approved-dark.png',
    srcLight: '/assets/badges/saashub-approved-light.png',
    width: 300,
    height: 100,
  },
  {
    id: 'peerpush',
    href: 'https://peerpush.com/p/coppice',
    alt: 'Coppice on PeerPush',
    src: '/assets/badges/peerpush-dark.png',
    srcLight: '/assets/badges/peerpush-light.png',
    width: 460,
    height: 130,
  },
];
