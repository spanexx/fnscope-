import React from 'react';
import type { ScopeDescriptor } from '../types/index';
import SourceControlDrawer from './SourceControlDrawer';
import type { SourceControlHostController } from './useSourceControlHost';

interface SourceControlHostProps {
  scope: ScopeDescriptor | null;
  controller: SourceControlHostController;
}

/** Mounts the overlay drawer from the App-level host controller. */
export default function SourceControlHost({ scope, controller }: SourceControlHostProps) {
  return (
    <SourceControlDrawer
      open={controller.open}
      scope={scope}
      data={controller.data}
      loading={controller.loading}
      error={controller.error}
      focus={controller.focus}
      onClose={controller.close}
      onReview={controller.reviewArtifact}
      onReviewFile={controller.reviewFile}
    />
  );
}
