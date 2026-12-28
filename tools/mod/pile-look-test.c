/* Which hovered places ask for a look at an Extra Deck (pile-look-logic.h), without the game. */
#include <assert.h>
#include <stdio.h>
#include "pile-look-logic.h"

int main(void) {
    assert(yo3_pile_look(0x4000u|0xcu<<1)==0xc00);          /* this side's */
    assert(yo3_pile_look(0x4000u|0xcu<<1|14u<<6)==0xc00);   /* whatever its top card's index */
    assert(yo3_pile_look(0x4000u|0xcu<<1|1u)==0xc01);       /* the other side's: the server shows nothing for it */
    assert(yo3_pile_look(0xcu<<1)==-1);             /* the pointer is on nothing now */
    for(unsigned zone=0; zone<0x20; ++zone) if(zone!=0xc) assert(yo3_pile_look(0x4000u|zone<<1)==-1);
    puts("PASS: only an Extra Deck pile under the pointer asks for a look");
    return 0;
}
