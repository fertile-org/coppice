import { z } from 'zod';
import { idSchema } from './id';

export const wikiScopeKindSchema = z.enum(['global', 'repo']);

export const wikiScopeSchema = z.object({
  kind: wikiScopeKindSchema,
  repoId: idSchema.optional(),
});

export type WikiScope = z.infer<typeof wikiScopeSchema>;

export type WikiTreeEntry =
  | {
      kind: 'page';
      path: string;
      title: string;
      mustFollow: boolean;
      overrides?: boolean;
    }
  | {
      kind: 'folder';
      name: string;
      children: WikiTreeEntry[];
    };

const wikiTreeEntrySchema: z.ZodType<WikiTreeEntry> = z.lazy(() =>
  z.union([
    z.object({
      kind: z.literal('page'),
      path: z.string(),
      title: z.string(),
      mustFollow: z.boolean(),
      overrides: z.boolean().optional(),
    }),
    z.object({
      kind: z.literal('folder'),
      name: z.string(),
      children: z.array(wikiTreeEntrySchema),
    }),
  ]),
);

export const wikiTreeNodeSchema = z.object({
  scope: wikiScopeSchema,
  name: z.string(),
  error: z.string().optional(),
  children: z.array(wikiTreeEntrySchema),
});

export const wikiTreeSchema = z.object({
  nodes: z.array(wikiTreeNodeSchema),
});

export type WikiTree = z.infer<typeof wikiTreeSchema>;
export type WikiTreeNode = z.infer<typeof wikiTreeNodeSchema>;

export const wikiPageSchema = z.object({
  scope: wikiScopeSchema,
  path: z.string(),
  title: z.string(),
  mustFollow: z.boolean(),
  description: z.string(),
  body: z.string(),
});

export type WikiPage = z.infer<typeof wikiPageSchema>;
