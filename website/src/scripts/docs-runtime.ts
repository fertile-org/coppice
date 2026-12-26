type DocsCopy = {
  play: string;
  pause: string;
  zoom: string;
  close: string;
  anchor: string;
};

function copyFrom(root: HTMLElement): DocsCopy {
  return {
    play: root.dataset.docsPlay || 'Play',
    pause: root.dataset.docsPause || 'Pause',
    zoom: root.dataset.docsZoom || 'Enlarge image',
    close: root.dataset.docsClose || 'Close',
    anchor: root.dataset.docsAnchor || 'Link to this section',
  };
}

function headingLabel(heading: HTMLElement): string {
  const clone = heading.cloneNode(true) as HTMLElement;
  clone.querySelectorAll('.docs-anchor').forEach((node) => node.remove());
  return (clone.textContent || '').trim();
}

function headingId(heading: HTMLElement): string {
  if (heading.id) return heading.id;
  const previous = heading.previousElementSibling;
  if (previous instanceof HTMLAnchorElement && previous.id) return previous.id;
  const slug = headingLabel(heading)
    .toLowerCase()
    .replace(/[^\p{Letter}\p{Number}]+/gu, '-')
    .replace(/^-+|-+$/g, '');
  heading.id = slug || heading.tagName.toLowerCase();
  return heading.id;
}

function articleHeadings(article: HTMLElement): HTMLElement[] {
  return [...article.querySelectorAll<HTMLElement>('h2, h3')].filter(
    (heading) => !heading.closest('.docs-page-header') && !heading.closest('.docs-next'),
  );
}

function buildToc(article: HTMLElement, lists: HTMLElement[]) {
  const headings = articleHeadings(article);
  for (const list of lists) {
    list.replaceChildren();
    if (!headings.length) {
      list.closest('.docs-toc, .docs-toc-disclosure')?.setAttribute('hidden', '');
      continue;
    }
    list.closest('.docs-toc, .docs-toc-disclosure')?.removeAttribute('hidden');
    for (const heading of headings) {
      const id = headingId(heading);
      const item = document.createElement('li');
      item.className = heading.tagName === 'H3' ? 'docs-toc-sub' : 'docs-toc-item';
      const link = document.createElement('a');
      link.href = `#${id}`;
      link.textContent = headingLabel(heading) || id;
      item.append(link);
      list.append(item);
    }
  }
  return headings;
}

function setActive(lists: HTMLElement[], id: string) {
  for (const list of lists) {
    for (const link of list.querySelectorAll('a')) {
      const active = link.getAttribute('href') === `#${id}`;
      link.classList.toggle('is-active', active);
      if (active) link.setAttribute('aria-current', 'location');
      else link.removeAttribute('aria-current');
    }
  }
}

function watchHeadings(headings: HTMLElement[], lists: HTMLElement[]) {
  if (!headings.length) return;
  const visible = new Map<string, number>();
  const observer = new IntersectionObserver(
    (entries) => {
      for (const entry of entries) {
        const id = (entry.target as HTMLElement).id;
        if (!id) continue;
        if (entry.isIntersecting) visible.set(id, entry.intersectionRatio);
        else visible.delete(id);
      }
      const ranked = headings
        .map((heading) => heading.id)
        .filter((id) => visible.has(id));
      const current = ranked[0] || headings.find((heading) => heading.getBoundingClientRect().top < 140)?.id;
      if (current) setActive(lists, current);
    },
    { rootMargin: '-20% 0px -65% 0px', threshold: [0, 0.25, 1] },
  );
  for (const heading of headings) observer.observe(heading);
}

function addAnchors(article: HTMLElement, label: string) {
  for (const heading of articleHeadings(article)) {
    if (heading.querySelector('.docs-anchor')) continue;
    const id = headingId(heading);
    const anchor = document.createElement('a');
    anchor.className = 'docs-anchor';
    anchor.href = `#${id}`;
    anchor.setAttribute('aria-label', label);
    anchor.textContent = '#';
    heading.append(anchor);
  }
}

function ensureLightbox(copy: DocsCopy): HTMLDialogElement {
  const existing = document.querySelector<HTMLDialogElement>('.docs-lightbox');
  if (existing) return existing;
  const dialog = document.createElement('dialog');
  dialog.className = 'docs-lightbox';
  dialog.innerHTML = `
    <form method="dialog" class="docs-lightbox-bar">
      <button type="submit" class="docs-lightbox-close">${copy.close}</button>
    </form>
    <img alt="" />
  `;
  dialog.addEventListener('click', (event) => {
    if (event.target === dialog) dialog.close();
  });
  document.body.append(dialog);
  return dialog;
}

function openLightbox(dialog: HTMLDialogElement, src: string, alt: string) {
  const image = dialog.querySelector('img');
  if (!(image instanceof HTMLImageElement)) return;
  image.src = src;
  image.alt = alt;
  if (typeof dialog.showModal === 'function') dialog.showModal();
}

function wrapTables(article: HTMLElement) {
  for (const table of article.querySelectorAll('table')) {
    if (table.parentElement?.classList.contains('docs-table-wrap')) continue;
    const wrap = document.createElement('div');
    wrap.className = 'docs-table-wrap';
    table.replaceWith(wrap);
    wrap.append(table);
  }
}

function enhanceFigures(article: HTMLElement, copy: DocsCopy, dialog: HTMLDialogElement) {
  for (const figure of article.querySelectorAll('figure')) {
    if (figure.classList.contains('docs-media')) continue;
    figure.classList.add('docs-media');
    const image = figure.querySelector('img');
    if (!(image instanceof HTMLImageElement) || image.closest('.docs-media-zoom')) continue;
    const stage = document.createElement('div');
    stage.className = 'docs-media-stage';
    const button = document.createElement('button');
    button.type = 'button';
    button.className = 'docs-media-zoom';
    button.setAttribute('aria-haspopup', 'dialog');
    button.setAttribute('aria-label', copy.zoom);
    image.replaceWith(stage);
    button.append(image);
    stage.append(button);
  }

  for (const button of article.querySelectorAll<HTMLButtonElement>('.docs-media-zoom')) {
    if (!button.getAttribute('aria-label')) button.setAttribute('aria-label', copy.zoom);
    button.addEventListener('click', () => {
      const image = button.querySelector('img');
      if (!(image instanceof HTMLImageElement) || !image.src) return;
      openLightbox(dialog, image.currentSrc || image.src, image.alt);
    });
  }
}

function setupVideos(root: HTMLElement, copy: DocsCopy) {
  const reduce = window.matchMedia('(prefers-reduced-motion: reduce)').matches;
  for (const media of root.querySelectorAll<HTMLElement>('.docs-media-video')) {
    const video = media.querySelector('video');
    const toggle = media.querySelector<HTMLButtonElement>('.docs-media-toggle');
    if (!(video instanceof HTMLVideoElement) || !toggle) continue;
    const playLabel = toggle.querySelector('.docs-media-toggle-play');
    const pauseLabel = toggle.querySelector('.docs-media-toggle-pause');
    if (playLabel) playLabel.textContent = copy.play;
    if (pauseLabel) pauseLabel.textContent = copy.pause;

    const sync = () => {
      const playing = !video.paused && !video.ended;
      media.classList.toggle('is-playing', playing);
      toggle.setAttribute('aria-pressed', String(playing));
      toggle.setAttribute('aria-label', playing ? copy.pause : copy.play);
    };

    if (reduce) {
      video.pause();
      video.removeAttribute('autoplay');
      media.classList.add('is-reduced');
      sync();
    } else {
      video.play().catch(() => undefined);
      sync();
    }

    toggle.addEventListener('click', () => {
      if (video.paused) video.play().catch(() => undefined);
      else video.pause();
    });
    video.addEventListener('play', sync);
    video.addEventListener('pause', sync);
  }
}

function setupNav(shell: HTMLElement) {
  const toggle = shell.querySelector<HTMLButtonElement>('.docs-nav-open');
  const nav = shell.querySelector<HTMLElement>('.docs-nav');
  if (!toggle || !nav) return;
  toggle.addEventListener('click', () => {
    const open = toggle.getAttribute('aria-expanded') !== 'true';
    toggle.setAttribute('aria-expanded', String(open));
    nav.toggleAttribute('data-open', open);
  });
}

function setupAdvanced() {
  const toggle = document.querySelector('.docs-nav-toggle');
  const panel = document.getElementById('docs-nav-advanced');
  if (toggle instanceof HTMLButtonElement && panel) {
    toggle.addEventListener('click', () => {
      const open = toggle.getAttribute('aria-expanded') !== 'true';
      toggle.setAttribute('aria-expanded', String(open));
      panel.hidden = !open;
    });
  }
}

export function startDocsRuntime() {
  const shell = document.querySelector<HTMLElement>('.docs-shell');
  const article = document.querySelector<HTMLElement>('.docs-shell .prose');
  if (!shell || !article) return;
  const copy = copyFrom(shell);
  setupNav(shell);
  setupAdvanced();
  addAnchors(article, copy.anchor);
  const lists = [...shell.querySelectorAll<HTMLElement>('.docs-toc-list')];
  const headings = buildToc(article, lists);
  watchHeadings(headings, lists);
  const dialog = ensureLightbox(copy);
  wrapTables(article);
  enhanceFigures(article, copy, dialog);
  setupVideos(shell, copy);
}

if (document.readyState === 'loading') {
  document.addEventListener('DOMContentLoaded', startDocsRuntime);
} else {
  startDocsRuntime();
}
