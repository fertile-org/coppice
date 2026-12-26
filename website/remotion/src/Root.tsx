import React from 'react';
import { Composition } from 'remotion';
import { HeroTour } from './hero/HeroTour';
import { AgentsScene, DiffScene, DownloadScene, TicketScene } from './scenes';
import { FPS as HERO_FPS, HERO_FRAMES } from './hero/timeline';
import { DIFF_DURATION, DURATION, FPS, STEP_DURATION } from './theme';
import {
  BacklogTicketStill,
  BrowserSignInStill,
  DesignOptionsStill,
  DiffReviewStill,
  KnowledgeBaseStill,
  ModelPickerStill,
  NewAgentStill,
  PlanReviewStill,
  PluginMarketplaceStill,
  QaEvidenceStill,
  SignInCardStill,
  TicketCardStill,
} from './docs/stills';
import { BoardWorkflowVideo, DiffAndAcceptVideo, PlanAndDesignVideo } from './docs/videos';
import { BOARD_FRAMES, DIFF_FRAMES, FPS as DOCS_FPS, PLAN_FRAMES } from './docs/timeline';

const docsStill = { width: 1440, height: 900, fps: DOCS_FPS, durationInFrames: 1 };

const size = { width: 960, height: 600, fps: FPS, durationInFrames: DURATION };

export function RemotionRoot() {
  return (
    <>
      <Composition id="Download" component={DownloadScene} {...size} />
      <Composition id="Agents" component={AgentsScene} {...size} durationInFrames={STEP_DURATION} />
      <Composition id="Ticket" component={TicketScene} {...size} durationInFrames={STEP_DURATION} />
      <Composition id="Diff" component={DiffScene} {...size} durationInFrames={DIFF_DURATION} />
      <Composition
        id="Marketing"
        component={HeroTour}
        width={1440}
        height={900}
        fps={HERO_FPS}
        durationInFrames={HERO_FRAMES}
      />
      <Composition id="DocsNewAgent" component={NewAgentStill} {...docsStill} />
      <Composition id="DocsBacklogTicket" component={BacklogTicketStill} {...docsStill} />
      <Composition id="DocsModelPicker" component={ModelPickerStill} {...docsStill} />
      <Composition id="DocsPluginMarketplace" component={PluginMarketplaceStill} {...docsStill} />
      <Composition id="DocsSignInCard" component={SignInCardStill} {...docsStill} />
      <Composition id="DocsBrowserSignIn" component={BrowserSignInStill} {...docsStill} />
      <Composition id="DocsPlanReview" component={PlanReviewStill} {...docsStill} />
      <Composition id="DocsDesignOptions" component={DesignOptionsStill} {...docsStill} />
      <Composition id="DocsDiffReview" component={DiffReviewStill} {...docsStill} />
      <Composition id="DocsQaEvidence" component={QaEvidenceStill} {...docsStill} />
      <Composition id="DocsTicketCard" component={TicketCardStill} {...docsStill} />
      <Composition id="DocsKnowledgeBase" component={KnowledgeBaseStill} {...docsStill} />
      <Composition
        id="DocsBoardWorkflow"
        component={BoardWorkflowVideo}
        width={1440}
        height={900}
        fps={DOCS_FPS}
        durationInFrames={BOARD_FRAMES}
      />
      <Composition
        id="DocsPlanAndDesign"
        component={PlanAndDesignVideo}
        width={1440}
        height={900}
        fps={DOCS_FPS}
        durationInFrames={PLAN_FRAMES}
      />
      <Composition
        id="DocsDiffAndAccept"
        component={DiffAndAcceptVideo}
        width={1440}
        height={900}
        fps={DOCS_FPS}
        durationInFrames={DIFF_FRAMES}
      />
    </>
  );
}
