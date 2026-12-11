import { AGENT_CLIS, PRIMARY_KEYWORD, SECONDARY_KEYWORD } from '../content/agents.ts';
import { publicHref } from '../i18n/paths.ts';

/** schema.org JSON-LD. Pages share one Organization, WebSite and SoftwareApplication, linked by `@id`. */

export type Thing = Record<string, unknown>;

const REPO = 'https://github.com/fertile-org/coppice';

export type SiteRef = { site: string; base?: string };

function url(ref: SiteRef, pathname: string): string {
  return publicHref(pathname, ref.base, ref.site);
}

export const ids = {
  organization: (ref: SiteRef) => `${url(ref, '/')}#organization`,
  website: (ref: SiteRef) => `${url(ref, '/')}#website`,
  software: (ref: SiteRef) => `${url(ref, '/')}#software`,
};

export function organization(ref: SiteRef): Thing {
  return {
    '@type': 'Organization',
    '@id': ids.organization(ref),
    name: 'Coppice',
    url: url(ref, '/'),
    logo: { '@type': 'ImageObject', url: url(ref, '/apple-touch-icon.png'), width: 180, height: 180 },
    sameAs: [REPO],
  };
}

export function website(ref: SiteRef, languages: readonly string[]): Thing {
  return {
    '@type': 'WebSite',
    '@id': ids.website(ref),
    name: 'Coppice',
    url: url(ref, '/'),
    inLanguage: [...languages],
    publisher: { '@id': ids.organization(ref) },
  };
}

export function softwareApplication(
  ref: SiteRef,
  options: { description: string; inLanguage: string; image: string; screenshot: string },
): Thing {
  return {
    '@type': 'SoftwareApplication',
    '@id': ids.software(ref),
    name: 'Coppice',
    description: options.description,
    url: url(ref, '/'),
    downloadUrl: url(ref, '/download'),
    applicationCategory: 'DeveloperApplication',
    applicationSubCategory: PRIMARY_KEYWORD,
    operatingSystem: 'macOS, Linux',
    isAccessibleForFree: true,
    offers: { '@type': 'Offer', price: '0', priceCurrency: 'USD' },
    license: 'https://www.apache.org/licenses/LICENSE-2.0',
    codeRepository: REPO,
    image: options.image,
    screenshot: options.screenshot,
    inLanguage: options.inLanguage,
    keywords: [PRIMARY_KEYWORD, SECONDARY_KEYWORD, ...AGENT_CLIS].join(', '),
    featureList: [
      'Chat to explore, then a ticket with its own git worktree, a plan, and a reviewable diff',
      'Clickable UI mockups before code is written, when a ticket changes what people see',
      'Comments on a line of the diff go back to the agent. Accept and Merge stay separate',
      'Pick the model for each role',
      `Works with ${AGENT_CLIS.join(', ')}`,
    ],
    publisher: { '@id': ids.organization(ref) },
  };
}

export type Crumb = { name: string; pathname: string };

export function breadcrumbList(ref: SiteRef, crumbs: readonly Crumb[]): Thing {
  return {
    '@type': 'BreadcrumbList',
    itemListElement: crumbs.map((crumb, index) => ({
      '@type': 'ListItem',
      position: index + 1,
      name: crumb.name,
      item: url(ref, crumb.pathname),
    })),
  };
}

export function techArticle(
  ref: SiteRef,
  options: {
    headline: string;
    description: string;
    pathname: string;
    inLanguage: string;
    image: string;
    dateModified?: string;
    keywords?: readonly string[];
  },
): Thing {
  const page = url(ref, options.pathname);
  return {
    '@type': 'TechArticle',
    '@id': `${page}#article`,
    headline: options.headline,
    description: options.description,
    url: page,
    mainEntityOfPage: page,
    inLanguage: options.inLanguage,
    image: options.image,
    ...(options.dateModified ? { dateModified: options.dateModified } : {}),
    ...(options.keywords?.length ? { keywords: options.keywords.join(', ') } : {}),
    about: { '@id': ids.software(ref) },
    isPartOf: { '@id': ids.website(ref) },
    publisher: { '@id': ids.organization(ref) },
  };
}

export function blog(
  ref: SiteRef,
  options: {
    name: string;
    description: string;
    pathname: string;
    inLanguage: string;
    posts?: readonly { headline: string; pathname: string }[];
  },
): Thing {
  const page = url(ref, options.pathname);
  const posts = options.posts ?? [];
  return {
    '@type': 'Blog',
    '@id': `${page}#blog`,
    name: options.name,
    description: options.description,
    url: page,
    inLanguage: options.inLanguage,
    ...(posts.length
      ? {
          blogPost: posts.map((post) => ({
            '@type': 'BlogPosting',
            headline: post.headline,
            url: url(ref, post.pathname),
          })),
        }
      : {}),
    publisher: { '@id': ids.organization(ref) },
    isPartOf: { '@id': ids.website(ref) },
  };
}

export function blogPosting(
  ref: SiteRef,
  options: {
    headline: string;
    description: string;
    pathname: string;
    inLanguage: string;
    datePublished: string;
    dateModified: string;
    authorName: string;
    authorType: 'Person' | 'Organization';
    image: string;
    keywords?: readonly string[];
  },
): Thing {
  const page = url(ref, options.pathname);
  return {
    '@type': 'BlogPosting',
    '@id': `${page}#post`,
    headline: options.headline,
    description: options.description,
    url: page,
    mainEntityOfPage: page,
    datePublished: options.datePublished,
    dateModified: options.dateModified,
    inLanguage: options.inLanguage,
    image: options.image,
    author: { '@type': options.authorType, name: options.authorName },
    ...(options.keywords?.length ? { keywords: options.keywords.join(', ') } : {}),
    publisher: { '@id': ids.organization(ref) },
    isPartOf: { '@id': ids.website(ref) },
  };
}

/** One `@graph` document. `<` is escaped so the JSON cannot close the script tag. */
export function jsonLd(items: readonly Thing[]): string {
  return JSON.stringify({ '@context': 'https://schema.org', '@graph': items }).replace(/</g, '\\u003c');
}
