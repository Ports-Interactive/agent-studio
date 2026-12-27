// What a reply shows of each kind, in chats of their own beside the design's: a picture, five, tables, a document, a
// sound and a model, what is still being made, a question that takes several answers, and what the design has none of, a
// video, a comparison and what could not be read. The page has the chats once they are added (dump.mjs), the window in
// the places that ask for them.

/** Adds the chats to the page. Read in the page. */
export const kinds = () => {
  const at = '11:30';
  const chat = (id, title, asked, parts, drawing) => {
    const own = newChat({ id, title, p: 'tidepool', m: 'opus', a: 'a1', ctx: 20, branch: 'main' });
    CHATS.push(own);
    told(own, at, asked, parts, { took: 41, cost: 0.2 });
    Object.assign(own, { state: 'done', why: 'Finished' });
    if (drawing) {
      own.log.push(mine(drawing.asked));
      begin(own, drawing.beats);
      // As far as the first of what it draws, or what it asks.
      const draws_ = () => own.ask || own.log.at(-1).parts?.some((part) => part.k === 'made' && part.lines > 0);
      for (let t = 0; t < 90 && !draws_(); t += 0.25) step(own, 0.25);
    }
    return own;
  };
  chat('one', 'One picture', 'Show me the page after the change.', [P('This is the page now, with the chart on top:'), made_('after'), P('The table stays below it.')]);
  chat('five', 'Five pictures', 'Show me the harbours, and the icons.', [P('Two harbours, the page before and after, and the first icon:'), made_('novo', 'farol', 'before', 'after', 'iconA')]);
  chat('tables', 'Two tables', 'Which readings came in today?', [P('Three stations, and each reading of the buoys:'), made_('stations'), made_('readings')]);
  chat('files', 'A document, a sound and a model', 'Bring me the plan, the horn and the lantern.', [P('The plan as it stands, the horn as it sounds in fog, and the lantern:'), made_('plan'), made_('horn'), made_('lantern')]);
  chat('mine', 'My own pictures', 'Why do these two differ?', [P('The second one was taken after the change, so its chart stands on top.')]);
  CHATS.at(-1).log.find((one) => one.k === 'me').images = ['before', 'after'];
  chat('making', 'Being made', 'Are the icons there?', [P('Not yet.')], { asked: 'Draw three of them.', beats: [B.say('Three drawings of the same lantern, from plain to night.'), B.make(['iconA', 'iconB', 'iconC'])] });
  chat('several', 'Several answers', 'Is the wind there?', [P('Not yet.')], { asked: 'Then put it on the page.', beats: [B.ask([{ ask: 'Where should the wind stand?', several: true, options: [['Below the chart', 'An arrow for each hour'], ['On the map', 'One for each harbour'], ['In the table', 'A column of its own']] }])] });
  // One that asks tells of it over the page, which belongs to none of these.
  S.alerts = [];
  draw();
};
