#ifndef YO3_PILE_LOOK_LOGIC_H
#define YO3_PILE_LOOK_LOGIC_H
/* Which piles can be looked through (pile-look.h), what the list shows and its title. No Windows calls:
 * pile-look-test.c runs it. */
#include <stdint.h>
#include <stdio.h>
#include <string.h>
#define YO3_LOOK_EXTRA 0xcu
#define YO3_LOOK_GRAVE 0xeu
#define YO3_LOOK_BANISHED 0xfu
#define YO3_LOOK_CARDS 250u       /* the engine's list holds 300 */
#define YO3_LOOK_THEIRS 0x8000u   /* a list mark: the opponent's card */
#define YO3_DETAILS_BIT (1u<<1)   /* the card menu's "See Details" */

/* The pile under the pointer as side | zone << 8, or -1. The hovered place's word: bit 0 the side, bits 1-5 the zone,
 * bits 6-13 the index, 0x4000 hovering. Never a Deck, a hand or the opponent's Extra Deck. `local` is this client's side. */
static int yo3_pile_look(unsigned word, unsigned local) {
    unsigned zone=word>>1&0x1fu, side=(word&1u)!=(local&1u);
    if(!(word&0x4000u)) return -1;
    if(zone!=YO3_LOOK_GRAVE && zone!=YO3_LOOK_BANISHED && (zone!=YO3_LOOK_EXTRA || side)) return -1;
    return (int)(side | zone<<8);
}

/* The cards a look lists, of a pile's CARD_Prop rows from its bottom (0: a card this client isn't told). A Graveyard or
 * banished pile lists its newest first, as the server's lists do, without its face-down cards; an Extra Deck with a card
 * not told is a partner's hidden one, and lists nothing. Returns how many. */
static unsigned yo3_pile_rows(unsigned zone, const uint32_t *rows, unsigned n, uint32_t *out) {
    unsigned kept=0;
    if(n>YO3_LOOK_CARDS) n=YO3_LOOK_CARDS;
    for(unsigned i=0;i<n;++i) {
        uint32_t row=rows[zone==YO3_LOOK_EXTRA?i:n-1-i];
        if(row) out[kept++]=row;
        else if(zone==YO3_LOOK_EXTRA) return 0;
    }
    return kept;
}

typedef struct { uint32_t id, p[4]; } Yo3Command;
/* What the duel's next commands do to an open look's list: 0 play on around it, 1 need it closed, -1 not to be told yet
 * (the rest of the batch is still coming). The game runs the data commands (from 1000 on, below the server's own 0x5F0
 * ones) together with the first real command after them. Those of a list or message (0x3EC-0x3F3) overwrite what the look
 * shows; a dialog (0x36), a list (0x37), the wait for the player (4) and the duel's end (2) take the screen. Not so a
 * chain question {3, _, level, on the field}, which comes with a wait before it at nearly every step: `asks` tells whether
 * the player's Activation Message option shows that level, and one asked on the field first answers so, unseen. */
static int yo3_look_ends(const Yo3Command *next, unsigned n, int (*asks)(uint32_t level)) {
    int taken=0;
    for(unsigned i=0;i<n;++i) {
        uint32_t id=next[i].id;
        if((id>=0x3ec && id<=0x3f3) || id==4) { taken=1; continue; }
        if(id>=1000 && id<0x5f0) continue;
        if(id==0x36 && next[i].p[0]==3) return next[i].p[3]!=1 && asks(next[i].p[2]);
        return taken || id==0x36 || id==0x37 || id==2;
    }
    return taken?-1:0;
}

/* The characters' speeches (0x43-0x4E), which fill the screen and take the list away: not played while one is open, as with
 * the duel option Speech off. */
static int yo3_look_silences(uint32_t id) { return id>=0x43 && id<=0x4e; }

/* The game's own titles (the duel prompts): "Your/Opponent's Extra Deck", "... Graveyard", "... Removed Cards". */
static unsigned yo3_pile_title(int place) {
    unsigned zone=(unsigned)place>>8;
    return (zone==YO3_LOOK_EXTRA?582u:zone==YO3_LOOK_GRAVE?586u:588u)+((unsigned)place&1u);
}

/* A partner's Extra Deck's title, in the game's language (0 Japanese, 1 English, German, French, Italian, Spanish,
 * Korean). The list shows HTML, so the name's markup characters are escaped. */
static void yo3_partner_extra_title(int language, const char *name, char *out, size_t size) {
    static const char *const words[7]={"%sのエクストラデッキ","%s's Extra Deck","Extra Deck von %s","Extra Deck de %s",
        "Extra Deck di %s","Deck Extra de %s","%s의 엑스트라 덱"};
    char safe[400]; size_t n=0;
    for(; *name && n+6<sizeof safe; ++name) {
        const char *as=*name=='<'?"&lt;":*name=='>'?"&gt;":*name=='&'?"&amp;":NULL;
        if(as) { strcpy(safe+n,as); n+=strlen(as); } else safe[n++]=*name;
    }
    safe[n]=0;
    snprintf(out,size,words[language>=0 && language<7?language:1],safe);
}
#endif
