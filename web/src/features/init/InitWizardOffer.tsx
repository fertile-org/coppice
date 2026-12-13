import { useEffect, useState } from 'react';
import { useNavigate } from 'react-router-dom';
import { useToast } from '../../components/ToastProvider';
import { turnedOnToast } from '../tools/connectorCopy';
import { useSession } from '../auth/useSession';
import { setLastBoardId, useBoards } from '../boards/useBoards';
import { useRepos } from '../repos/useRepos';
import { BrandLogo } from '../../components/BrandLogo';
import { INIT_COPY } from './copy';
import { InitWizard, type InitCreated } from './InitWizard';
import { initWizardFlag, setInitWizardFlag } from './storage';

const INTRO_SLIDES = [
  {
    title: INIT_COPY.introSlide1Title,
    body: INIT_COPY.introSlide1Body,
    art: 'board' as const,
  },
  {
    title: INIT_COPY.introSlide2Title,
    body: INIT_COPY.introSlide2Body,
    art: 'flow' as const,
  },
  {
    title: INIT_COPY.introSlide3Title,
    body: INIT_COPY.introSlide3Body,
    art: 'setup' as const,
  },
];

/** Offers the wizard once on an empty desktop workspace, as a welcome page. */
export function InitWizardOffer() {
  const { desktopMode, user } = useSession();
  const navigate = useNavigate();
  const toast = useToast();
  const [open, setOpen] = useState(false);
  const [offered, setOffered] = useState(false);
  const [settled, setSettled] = useState(false);
  const [introSlide, setIntroSlide] = useState(0);
  const [showIntro, setShowIntro] = useState(true);
  // Candidate before boards load so repos start in parallel with boards.
  const candidate =
    desktopMode && user?.role === 'admin' && initWizardFlag() == null;
  const boards = useBoards();
  const repos = useRepos({ enabled: candidate });
  const pending = candidate && !settled;

  useEffect(() => {
    if (!candidate) {
      setSettled(true);
      return;
    }
    if (offered) return;

    if (boards.isError || repos.isError) {
      setSettled(true);
      return;
    }

    const boardsDone = boards.isFetched;
    const reposDone = repos.isFetched;
    const hasBoards = boardsDone && (boards.data?.length ?? 0) > 0;
    const hasRepos = reposDone && (repos.data?.length ?? 0) > 0;
    if (hasBoards || hasRepos) {
      setSettled(true);
      return;
    }

    if (!boardsDone || !reposDone) return;

    setSettled(true);
    setOffered(true);
    setOpen(true);
    setShowIntro(true);
    setIntroSlide(0);
  }, [
    boards.data,
    boards.isError,
    boards.isFetched,
    candidate,
    offered,
    repos.data,
    repos.isError,
    repos.isFetched,
  ]);

  function finish(created: InitCreated) {
    setInitWizardFlag('done');
    setLastBoardId(created.boardId);
    if (created.connectorTurnedOn) {
      toast.success(turnedOnToast(created.connectorDisplayName));
    }
    setOpen(false);
    navigate(`/boards/${created.boardId}`);
  }

  if (!desktopMode || user?.role !== 'admin') return null;

  const slide = INTRO_SLIDES[introSlide] ?? INTRO_SLIDES[0];
  const lastSlide = introSlide >= INTRO_SLIDES.length - 1;

  return (
    <>
      <div
        data-testid="init-offer"
        data-settled={settled ? 'yes' : 'no'}
        data-open={open ? 'yes' : 'no'}
        hidden
      />
      {pending ? (
        // Covers the app shell while empty-workspace checks finish.
        <main
          className="coppice-grain fixed inset-0 z-50 overflow-y-auto bg-background"
          data-testid="init-cover"
          aria-busy="true"
        >
          <div className="mx-auto flex min-h-full w-full max-w-lg flex-col items-center justify-center px-4 py-12">
            <BrandLogo size={72} className="h-[72px] w-[72px]" />
          </div>
        </main>
      ) : open ? (
        // Covers the app shell: a new user sees a welcome, not an empty board.
        <main
          className="coppice-grain fixed inset-0 z-50 overflow-y-auto bg-background"
          data-testid="init-welcome"
        >
          <div className="mx-auto flex min-h-full w-full max-w-lg flex-col items-center px-4 py-12 text-center">
            <BrandLogo size={72} className="h-[72px] w-[72px]" />
            <h1 className="mt-4 font-display text-3xl font-semibold tracking-tight text-text-primary">
              {INIT_COPY.welcomeTitle}
            </h1>
            <p className="mt-2 max-w-md font-body text-sm text-text-secondary">
              {INIT_COPY.welcomeIntro}
            </p>
            <div className="mt-8 flex w-full justify-center">
              {showIntro ? (
                <section
                  aria-labelledby="init-intro-title"
                  className="w-full max-w-lg rounded-xl border border-border bg-surface-raised p-6 text-left shadow-sm"
                  data-testid="init-intro"
                >
                  <SlideArt kind={slide.art} />
                  <h2
                    id="init-intro-title"
                    className="font-display text-lg font-semibold text-bark-900"
                  >
                    {slide.title}
                  </h2>
                  <p className="mt-2 font-body text-sm text-text-secondary">{slide.body}</p>
                  <div
                    className="mt-4 flex items-center justify-center gap-2"
                    aria-label={`Slide ${introSlide + 1} of ${INTRO_SLIDES.length}`}
                  >
                    {INTRO_SLIDES.map((_, index) => (
                      <span
                        key={index}
                        aria-hidden
                        className={
                          index === introSlide
                            ? 'h-2 w-5 rounded-sm bg-moss-600'
                            : 'h-2 w-2 rounded-full bg-border'
                        }
                      />
                    ))}
                  </div>
                  <div className="mt-4 flex items-center justify-end gap-2">
                    <button
                      type="button"
                      onClick={() => setShowIntro(false)}
                      className="mr-auto rounded-md border border-border px-4 py-2 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-bark-300 hover:text-text-primary"
                    >
                      {INIT_COPY.skipIntro}
                    </button>
                    {introSlide > 0 && (
                      <button
                        type="button"
                        onClick={() => setIntroSlide((current) => current - 1)}
                        className="rounded-md border border-border px-4 py-2 font-body text-sm text-text-secondary transition-colors duration-fast hover:border-bark-300 hover:text-text-primary"
                      >
                        {INIT_COPY.back}
                      </button>
                    )}
                    <button
                      type="button"
                      onClick={() => {
                        if (lastSlide) setShowIntro(false);
                        else setIntroSlide((current) => current + 1);
                      }}
                      className="rounded-md bg-moss-600 px-4 py-2 font-body text-sm font-medium text-paper-50 transition-colors duration-fast hover:bg-moss-700"
                    >
                      {lastSlide ? INIT_COPY.startSetup : INIT_COPY.next}
                    </button>
                  </div>
                </section>
              ) : (
                <InitWizard
                  open
                  variant="page"
                  onSkip={() => {
                    setInitWizardFlag('skipped');
                    setOpen(false);
                  }}
                  onCreated={finish}
                />
              )}
            </div>
          </div>
        </main>
      ) : null}
    </>
  );
}

function SlideArt({ kind }: { kind: 'board' | 'flow' | 'setup' }) {
  if (kind === 'setup') {
    return (
      <div
        aria-hidden
        className="mb-4 flex h-[170px] items-center justify-center rounded-[10px] bg-paper-100 font-body text-sm text-text-secondary"
      >
        repo → board → team CLI
      </div>
    );
  }
  if (kind === 'flow') {
    return (
      <div
        aria-hidden
        className="mb-4 flex h-[170px] items-center justify-center gap-2 rounded-[10px] bg-paper-100 px-4"
      >
        {['Backlog', 'Ready', 'Done'].map((label) => (
          <div
            key={label}
            className="flex h-[100px] w-16 flex-col rounded-md bg-[#e8e4df] p-1.5"
          >
            <span className="mb-1 truncate font-body text-[10px] text-bark-600">{label}</span>
            <span className="mb-1 h-4 rounded bg-surface-raised shadow-sm" />
            <span className="h-4 rounded bg-surface-raised shadow-sm" />
          </div>
        ))}
      </div>
    );
  }
  return (
    <div
      aria-hidden
      className="mb-4 flex h-[170px] items-center justify-center gap-2.5 rounded-[10px] bg-paper-100"
    >
      <div className="h-[120px] w-[70px] rounded-md bg-[#e8e4df] p-1.5">
        <div className="mb-1.5 h-5 rounded bg-surface-raised shadow-sm" />
        <div className="h-5 rounded bg-surface-raised shadow-sm" />
      </div>
      <div className="h-[120px] w-[70px] rounded-md bg-moss-100 p-1.5">
        <div className="h-5 rounded bg-surface-raised shadow-sm" />
      </div>
      <div className="h-[120px] w-[70px] rounded-md bg-[#e8e4df] p-1.5">
        <div className="mb-1.5 h-5 rounded bg-surface-raised shadow-sm" />
        <div className="h-5 rounded bg-surface-raised shadow-sm" />
      </div>
      <div className="h-[120px] w-[70px] rounded-md bg-[#d4ead9] p-1.5">
        <div className="mb-1.5 h-5 rounded bg-surface-raised shadow-sm" />
        <div className="mb-1.5 h-5 rounded bg-surface-raised shadow-sm" />
        <div className="h-5 rounded bg-surface-raised shadow-sm" />
      </div>
    </div>
  );
}
