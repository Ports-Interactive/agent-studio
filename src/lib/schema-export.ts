import { z } from 'zod';

/**
 * The JSON Schemas the app reads the window's documents by (src/lib/sync-schema.test.ts and
 * workflow-schema.test.ts write them). The app fills in the default of a field that is absent, as
 * zod's parse does.
 */
type Export = Parameters<NonNullable<Parameters<typeof z.toJSONSchema>[1]>['override'] & {}>[0];

/** What a value that cannot be read is taken for (`.catch`) is no default of a field that may be
 * left out (`.optional`): zod leaves that one out, where its export calls the value a default. */
export function leaveOut({ zodSchema, jsonSchema }: Export) {
  const { def } = zodSchema._zod;
  if (def.type === 'optional' && def.innerType._zod.def.type === 'catch') delete jsonSchema.default;
}

/** The fields the app would fill in where the window leaves them out: none may be. */
export function filledIn({ zodSchema, jsonSchema, path }: Export): string[] {
  const { def } = zodSchema._zod;
  if (def.type !== 'object') return [];
  return Object.entries(def.shape).flatMap(([name, field]) => {
    const left = z.safeParse(field, undefined);
    const written = jsonSchema.properties?.[name];
    const fills = typeof written === 'object' && written.default !== undefined;
    return fills && left.success && left.data === undefined ? [[...path, name].join('.')] : [];
  });
}
