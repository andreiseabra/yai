/** The block tree the Rust side makes of a Markdown text. */
import type { Block } from "../../../apps/desktop/src/lib/protocol/Block";
export type { Block };
export type { Inline } from "../../../apps/desktop/src/lib/protocol/Inline";

export type ParseMarkdown = (text: string) => Promise<Block[]>;
