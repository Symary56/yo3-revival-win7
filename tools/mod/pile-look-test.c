/* Which piles can be looked through, what the list shows and its title (pile-look-logic.h), without the game. */
#include <assert.h>
#include <stdio.h>
#include "pile-look-logic.h"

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
    char title[500];
    yo3_partner_extra_title(1,"Yugi",title,sizeof title); assert(!strcmp(title,"Yugi's Extra Deck"));
    yo3_partner_extra_title(3,"a<b&",title,sizeof title); assert(!strcmp(title,"Extra Deck de a&lt;b&amp;"));
    yo3_partner_extra_title(9,"Yugi",title,sizeof title); assert(!strcmp(title,"Yugi's Extra Deck"));
    puts("PASS: Graveyards, banished cards and this side's Extra Deck can be looked through, nothing hidden shows");
    return 0;
}
