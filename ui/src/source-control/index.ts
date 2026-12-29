/**
 * Source Control UI module facade. Callers import from `./source-control`
 * (or `../source-control`) and never reach into private implementation files.
 */
export * from './changeFeed';
export * from './changeBlueprints';
export { default as ChangeDiffPopover, CHANGE_TONE_CLASS } from './ChangeDiffPopover';
export { default as ChangeBlueprintsPanel } from './ChangeBlueprintsPanel';
export { default as SourceControlDrawer } from './SourceControlDrawer';
export { default as SourceControlHost } from './SourceControlHost';
export { default as SourceControlTrigger } from './SourceControlTrigger';
export { useSourceControl, EMPTY_SOURCE_CONTROL } from './useSourceControl';
export { useDrawerResize } from './useDrawerResize';
export { useSourceControlHost } from './useSourceControlHost';
export { useCanvasChangeSync } from './useCanvasChangeSync';
export type { SourceControlHostController } from './useSourceControlHost';
export * from './sourceControlModel';
export { diffStats, parseUnifiedDiff, buildSplitRows } from './diffModel';
export type { DiffRow, SplitDiffRow, DiffStats } from './diffModel';
export type { SourceControlLineRange, SourceControlLineStatus } from '../components/fileEditorDecorations';
