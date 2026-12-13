// The round's topics in reading order (the picker's and agent control's files push them apart).
const DF_ORDER = ['fusion', 'families', 'defaults', 'orchestrators', 'guidance', 'chip', 'also'];
TOPICS.sort((a, b) => DF_ORDER.indexOf(a.id) - DF_ORDER.indexOf(b.id));
