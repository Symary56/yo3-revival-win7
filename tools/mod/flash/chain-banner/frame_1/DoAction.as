// The banner over a chain question answered on the field (tools/mod/card-places.h): the game's Ritual banner
// (dlg_ritual.swf) with no stars to show. The DLL loads this movie into its dialog, where it keeps the title bar and the
// two lines of text and masks the empty box for the stars away: whole, the window covered the opponent's cards. Lines past
// the second say what each lit card would do (chain_field.rs, `chain_effects`): they stand in the box, cut to their height.
var WIDTH = 471;
// The groove under the text ends here.
var HEIGHT = 90;
// The box: its lines' left edge and width, the first one's top, and a line's height.
var LEFT = 22;
var WIDEST = 424;
var TOP = 97;
var LINE = 21;
var dialog = this._parent;
var shownText = undefined;
var lines = 0;
this.createEmptyMovieClip("shown", 1);
this.createEmptyMovieClip("edge", 2);
dialog.dragReceiver.setMask(shown);

function cut(height)
{
   shown.clear();
   shown.beginFill(0, 100);
   shown.moveTo(0, 0);
   shown.lineTo(WIDTH, 0);
   shown.lineTo(WIDTH, height);
   shown.lineTo(0, height);
   shown.lineTo(0, 0);
   shown.endFill();
   // The window's own edge, along the cut.
   edge.clear();
   edge.lineStyle(2, 0x2A3F6A, 100);
   edge.moveTo(5, height - 1);
   edge.lineTo(WIDTH - 11, height - 1);
}

function effectLine(i, words)
{
   this.createTextField("line" + i, 10 + i, LEFT, TOP + i * LINE, 10, LINE);
   var t = this["line" + i];
   t.selectable = false;
   t.autoSize = "left";
   t.html = true;
   t.embedFonts = dialog.message.embedFonts;
   var format = dialog.message.getTextFormat();
   format.size = 15;
   format.align = "left";
   format.leading = 0;
   t.setNewTextFormat(format);
   t.htmlText = words;
   t.setTextFormat(format);
   if(t._width > WIDEST)
   {
      t._xscale = WIDEST / t._width * 100;
   }
}

function look()
{
   if(dialog.messageText == shownText)
   {
      return;
   }
   shownText = dialog.messageText;
   var all = shownText.split("\r").join("\n").split("<br>").join("\n").split("<BR>").join("\n").split("\n");
   for(var i = 0; i < lines; i++)
   {
      this["line" + i].removeTextField();
   }
   lines = Math.max(0, all.length - 2);
   for(var k = 0; k < lines; k++)
   {
      effectLine(k, all[k + 2]);
   }
   if(lines > 0)
   {
      dialog.message.htmlText = all[0] + "\n" + all[1];
   }
   cut(lines > 0 ? TOP + lines * LINE + 6 : HEIGHT);
}
cut(HEIGHT);
look();
this.onEnterFrame = look;
