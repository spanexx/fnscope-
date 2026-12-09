import React from 'react';
import { CircleSlash } from 'lucide-react';
import EmptyState from '../components/EmptyState';
import MapView from './MapView';
import NodeView from './NodeView';
import RawView from './RawView';
import SplitView from './SplitView';
import StoryView from './StoryView';
import type { CanvasViewProps } from './props';

/**
 * Single canvas entry point: every view is rendered for any primary selection,
 * or for scope mode when nothing is selected. Node owns the block canvas.
 */
export default function CanvasViews(props: CanvasViewProps) {
  if (props.view === 'node') return <NodeView {...props} />;

  if (!props.fn && props.schemas.length === 0 && props.drafts.length === 0) {
    return (
      <EmptyState
        icon={<CircleSlash className="h-4 w-4" aria-hidden="true" />}
        title="Nothing to inspect yet"
        description="Scan a folder for functions, or add a schema or draft block to design the data model."
      />
    );
  }

  switch (props.view) {
    case 'map':
      return <MapView {...props} />;
    case 'split':
      return <SplitView {...props} />;
    case 'raw':
      return <RawView {...props} />;
    case 'story':
    default:
      return <StoryView {...props} />;
  }
}

export { StoryView, MapView, SplitView, RawView, NodeView };
export type { CanvasViewProps } from './props';
