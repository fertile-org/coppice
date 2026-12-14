import React from 'react';
import { Composition } from 'remotion';
import { HeroTour } from './hero/HeroTour';
import { AgentsScene, DiffScene, DownloadScene, TicketScene } from './scenes';
import { FPS as HERO_FPS, HERO_FRAMES } from './hero/timeline';
import { DIFF_DURATION, DURATION, FPS, STEP_DURATION } from './theme';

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
    </>
  );
}
