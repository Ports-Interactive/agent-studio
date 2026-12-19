// Pure source oracle, invoked with synthetic inputs by the Rust tests.
import { readFileSync } from 'node:fs';
import { registerHooks } from 'node:module';
import { extname } from 'node:path';
registerHooks({
  resolve(name, context, next) {
    return next(
      context.parentURL?.endsWith('.ts') && name.startsWith('./') && !extname(name)
        ? name + '.ts'
        : name,
      context,
    );
  },
});
const load = (id) => import('../../../src/lib/' + id + '.ts');
const mentions = await load('mentions');
const commands = await load('commands');
const goals = await load('codex-goals');
const templates = await load('input-templates');
const context = await load('context');
const folders = await load('folders');
const locationModel = await load('locations');
const fleetModel = await load('fleet');
const icons = await load('folder-icons');

function oracle({
  kind,
  text,
  at,
  token,
  item,
  provider,
  snapshot,
  persistent,
  search,
  settings,
  location,
  key,
  values,
  draft,
}) {
  switch (kind) {
    case 'path':
      return [
        folders.isAbsolutePath(text),
        folders.expandHome(text, draft),
        folders.pathSegments(text),
        folders.compactPath(text),
        icons.folderIconContext(text),
        locationModel.folderName(text),
        locationModel.wslShare(text),
      ];
    case 'folder':
      return [
        folders.describeFolders(item),
        folders.filterFolders(item, { query: text, showHidden: persistent }).map((e) => e.path),
      ];
    case 'computer':
      return fleetModel
        .computerViews(item)
        .map((c) => [
          c.id,
          c.computerId,
          c.name,
          c.hostName,
          c.environments.map((e) => e.id),
          locationModel.computerFolderEnvironments(item, c.id).map((e) => e.id),
        ]);
    case 'inside':
      return [
        locationModel.insideDistribution(item, location),
        locationModel.locationExecutionEnvironment(item, location)?.id,
        locationModel.locationKey(location),
      ];
    case 'recent':
      return locationModel.knownLocations(item, text);
    case 'mention': {
      const hit = mentions.mentionQuery(text, at);
      const bytes = (index) => Buffer.byteLength(text.slice(0, index));
      return [
        hit && [hit.kind, hit.query, bytes(hit.start), bytes(hit.end)],
        mentions.hasMention(text, token),
        commands.commandQuery(text, at),
        commands.commandToken(text)?.[1],
      ];
    }
    case 'lookup':
      return mentions.mentionRequestSchema.safeParse(item).success;
    case 'shape':
      return mentions.mentionSchema.safeParse(item).success;
    case 'scope':
      return (
        context.contextKey(
          {
            ...settings,
            model: '',
            conversationId: key.startsWith('chat:') ? key.slice(5) : undefined,
          },
          location,
        ) + (key.startsWith('chat:') ? key.slice(5) : key)
      );
    case 'catalog':
      return commands
        .filterCommands(commands.commandChoices(provider, snapshot, persistent), search)
        .map((c) => [c.id, c.name, c.detail, c.title]);
    case 'intent':
      return [goals.goalCommand(text), goals.reviewCommand(text)];
    case 'template':
      try {
        const names = templates.templateFields(text);
        const content = templates.renderInputTemplate(text, values);
        return [names, content, templates.appendTemplateInput(draft, content)];
      } catch (e) {
        return e.message;
      }
    default:
      throw new Error('Unknown case');
  }
}
process.stdout.write(JSON.stringify(JSON.parse(readFileSync(0, 'utf8')).map(oracle)));
