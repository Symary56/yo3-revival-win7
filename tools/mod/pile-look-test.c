/* Which piles can be looked through, what the list shows and its title (pile-look-logic.h), without the game. */
#include <assert.h>
#include <stdio.h>
#include "pile-look-logic.h"

static int asks(uint32_t level) { return level>=2; } /* Semi Auto Cancel */

int main(void) {
    for(unsigned local=0; local<2; ++local) for(unsigned side=0; side<2; ++side) for(unsigned zone=0; zone<0x20; ++zone) {
        unsigned theirs=side!=local, word=zone<<1|side|14u<<6; /* whatever its top card's index */
        int open=zone==0xe || zone==0xf || (zone==0xc && !theirs);
        assert(yo3_pile_look(0x4000u|word,local)==(open?(int)(theirs|zone<<8):-1));
        assert(yo3_pile_look(word,local)==-1);             /* the pointer is on nothing now */
    }
    uint32_t out[YO3_LOOK_CARDS];
    const uint32_t pile[4]={10,0,30,40}, extra[3]={7,8,9};
    assert(yo3_pile_rows(0xe,pile,4,out)==3 && out[0]==40 && out[1]==30 && out[2]==10); /* newest first, face-down left out */
    assert(yo3_pile_rows(0xf,pile+1,1,out)==0);
    assert(yo3_pile_rows(0xc,extra,3,out)==3 && out[0]==7 && out[2]==9);
    assert(yo3_pile_rows(0xc,pile,4,out)==0);              /* a partner's hidden Extra Deck */
    static uint32_t many[400]; for(unsigned i=0;i<400;++i) many[i]=i+1;
    assert(yo3_pile_rows(0xe,many,400,out)==YO3_LOOK_CARDS);
    assert(yo3_pile_title(0xc00)==582 && yo3_pile_title(0xe01)==587 && yo3_pile_title(0xf00)==588);
    /* The duel plays on around the list until the game needs the player or the list's memory. */
#define ENDS(...) yo3_look_ends((const Yo3Command[]){__VA_ARGS__},sizeof (Yo3Command[]){__VA_ARGS__}/sizeof(Yo3Command),asks)
    assert(yo3_look_ends(NULL,0,asks)==0 && ENDS({1000,{0}},{0x1a,{0}},{4,{0}})==0 && ENDS({1000,{0}})==0 && ENDS({0x5f1,{0}},{4,{0}})==0);
    assert(ENDS({0x3f9,{0}},{0x3ef,{0}},{0x37,{0}})==1 && ENDS({0x3ec,{0}},{0x1a,{0}})==1 && ENDS({0x36,{14,1,0,1}})==1 && ENDS({2,{0}})==1);
    assert(ENDS({1000,{0}},{4,{2}})==-1 && ENDS({0x3ec,{0}})==-1);        /* the rest is still coming */
    assert(ENDS({4,{2}},{0x5f0,{0}})==1);
    /* A chain question: the wait and message before it count for nothing when nobody is asked. */
    assert(ENDS({4,{2}},{0x3ec,{0}},{0x3ed,{0}},{0x36,{3,1,1,0}})==0 && ENDS({4,{2}},{0x3ec,{0}},{0x36,{3,1,2,0}})==1);
    assert(ENDS({4,{2}},{0x3ec,{0}},{0x36,{3,1,2,1}})==0);            /* on the field: its own banner comes next */
    assert(yo3_look_silences(0x43) && yo3_look_silences(0x4e) && !yo3_look_silences(0x42) && !yo3_look_silences(0x4f));
    char title[500];
    yo3_partner_extra_title(1,"Yugi",title,sizeof title); assert(!strcmp(title,"Yugi's Extra Deck"));
    yo3_partner_extra_title(3,"a<b&",title,sizeof title); assert(!strcmp(title,"Extra Deck de a&lt;b&amp;"));
    yo3_partner_extra_title(9,"Yugi",title,sizeof title); assert(!strcmp(title,"Yugi's Extra Deck"));
    puts("PASS: Graveyards, banished cards and this side's Extra Deck can be looked through, nothing hidden shows");
    return 0;
}
