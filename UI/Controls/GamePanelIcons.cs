using Avalonia;
using Avalonia.Media;
using System;
using System.Collections.Generic;

namespace Mesen.Controls
{
	/// <summary>
	/// 12x12 pixel art icons for the panels displayed next to the game.
	/// #: main color, +: second color, o: white
	/// </summary>
	public class GamePanelIcon
	{
		private const int Size = 12;

		private readonly List<(Rect Area, char Color)> _pixels = new();

		private GamePanelIcon(params string[] rows)
		{
			for(int y = 0; y < rows.Length; y++) {
				for(int x = 0; x < rows[y].Length; x++) {
					char color = rows[y][x];
					if(color == '.') {
						continue;
					}

					int start = x;
					while(x + 1 < rows[y].Length && rows[y][x + 1] == color) {
						x++;
					}
					//Overlap the next row slightly to avoid visible seams
					_pixels.Add((new Rect(start, y, x - start + 1.02, 1.02), color));
				}
			}
		}

		public void Draw(DrawingContext context, Rect area, IBrush main, IBrush second, IBrush white)
		{
			double scale = Math.Min(area.Width, area.Height) / Size;
			using(context.PushTransform(Matrix.CreateScale(scale, scale) * Matrix.CreateTranslation(area.Center.X - Size * scale / 2, area.Center.Y - Size * scale / 2))) {
				foreach((Rect pixels, char color) in _pixels) {
					context.FillRectangle(color == '#' ? main : (color == '+' ? second : white), pixels);
				}
			}
		}

		public static readonly GamePanelIcon Sword = new(
			".....##.....",
			".....#o.....",
			".....#o.....",
			".....#o.....",
			".....#o.....",
			".....#o.....",
			".....#o.....",
			"...++++++...",
			"...+.++.+...",
			".....++.....",
			".....++.....",
			".....++....."
		);

		public static readonly GamePanelIcon Boomerang = new(
			"............",
			"..#######...",
			".#oooooo##..",
			".#o#####o#..",
			"..##...#o#..",
			".......#o#..",
			".......#o#..",
			".......#o#..",
			".......#o#..",
			"......#oo#..",
			"......####..",
			"............"
		);

		public static readonly GamePanelIcon Bomb = new(
			".......++...",
			"......+..+..",
			".....+......",
			"....###.....",
			"..#######...",
			".##oo#####..",
			".#oo######..",
			".#o#######..",
			".#########..",
			".#########..",
			"..#######...",
			"....###....."
		);

		public static readonly GamePanelIcon Arrow = new(
			".....##.....",
			"....####....",
			"...######...",
			".....++.....",
			".....++.....",
			".....++.....",
			".....++.....",
			".....++.....",
			"...o.++.o...",
			"...oo++oo...",
			"...oo++oo...",
			"....o..o...."
		);

		public static readonly GamePanelIcon Bow = new(
			"...####.....",
			"...o..##....",
			"...o...##...",
			"...o....##..",
			"...o....##..",
			"...o....++..",
			"...o....++..",
			"...o....##..",
			"...o....##..",
			"...o...##...",
			"...o..##....",
			"...####....."
		);

		public static readonly GamePanelIcon Candle = new(
			".....+......",
			".....++.....",
			"....+o+.....",
			"....+oo+....",
			".....++.....",
			"....####....",
			"....#o##....",
			"....#o##....",
			"....#o##....",
			"....####....",
			"..########..",
			"...######..."
		);

		public static readonly GamePanelIcon Flute = new(
			"............",
			".........##.",
			"........###.",
			".......#o#..",
			"......####..",
			".....#o##...",
			"....####....",
			"...#o##.....",
			"..####......",
			".++##.......",
			".+++........",
			"............"
		);

		public static readonly GamePanelIcon Food = new(
			"......####..",
			"....#######.",
			"...###oo###.",
			"...##o#####.",
			"...########.",
			"...########.",
			"....######..",
			"....####....",
			"...oo.......",
			".ooo........",
			".oo.........",
			"..o........."
		);

		public static readonly GamePanelIcon Potion = new(
			"....++++....",
			"....++++....",
			".....oo.....",
			".....oo.....",
			"....o##o....",
			"...o####o...",
			"..o######o..",
			"..o#o####o..",
			"..o#o####o..",
			"..o######o..",
			"...oooooo...",
			"............"
		);

		public static readonly GamePanelIcon Letter = new(
			"............",
			"............",
			".oooooooooo.",
			".o#oooooo#o.",
			".oo#oooo#oo.",
			".ooo#oo#ooo.",
			".oooo##oooo.",
			".oooooooooo.",
			".oooooooooo.",
			".oooooooooo.",
			"............",
			"............"
		);

		public static readonly GamePanelIcon Rod = new(
			"....####....",
			"...##oo##...",
			"...#o++o#...",
			"...##oo##...",
			"....####....",
			".....##.....",
			".....##.....",
			".....##.....",
			".....##.....",
			".....##.....",
			".....++.....",
			".....++....."
		);

		public static readonly GamePanelIcon Raft = new(
			".##.##.##.#.",
			".##.##.##.#.",
			"++++++++++++",
			".##.##.##.#.",
			".##.##.##.#.",
			".##.##.##.#.",
			".##.##.##.#.",
			".##.##.##.#.",
			"++++++++++++",
			".##.##.##.#.",
			".##.##.##.#.",
			"............"
		);

		public static readonly GamePanelIcon Book = new(
			"............",
			"..########..",
			"..#o######..",
			"..#o##+###..",
			"..#o#+++##..",
			"..#o##+###..",
			"..#o##+###..",
			"..#o######..",
			"..########..",
			"..#ooooooo..",
			"..########..",
			"............"
		);

		public static readonly GamePanelIcon Ring = new(
			"....####....",
			"...##o###...",
			"...######...",
			"....####....",
			"...++++++...",
			"..++....++..",
			".++......++.",
			".++......++.",
			".++......++.",
			"..++....++..",
			"...++++++...",
			"............"
		);

		public static readonly GamePanelIcon Ladder = new(
			"..##....##..",
			"..########..",
			"..##....##..",
			"..##....##..",
			"..########..",
			"..##....##..",
			"..##....##..",
			"..########..",
			"..##....##..",
			"..##....##..",
			"..########..",
			"..##....##.."
		);

		public static readonly GamePanelIcon Key = new(
			"....####....",
			"...##..##...",
			"...##..##...",
			"...##..##...",
			"....####....",
			".....##.....",
			".....##.....",
			".....##.....",
			".....####...",
			".....##.....",
			".....####...",
			".....##....."
		);

		public static readonly GamePanelIcon Bracelet = new(
			"............",
			"............",
			"...######...",
			"..########..",
			".##......##.",
			".#+......+#.",
			".#++....++#.",
			".##++++++##.",
			"..###oo###..",
			"...######...",
			"............",
			"............"
		);

		public static readonly GamePanelIcon Shield = new(
			".##########.",
			".#oooooooo#.",
			".#o##++##o#.",
			".#o##++##o#.",
			".#o++++++o#.",
			".#o++++++o#.",
			".#o##++##o#.",
			".#o##++##o#.",
			"..#o#++#o#..",
			"...#o++o#...",
			"....#oo#....",
			".....##....."
		);

		public static readonly GamePanelIcon Map = new(
			"............",
			".##......##.",
			".##########.",
			".#o##o##o##.",
			".####++####.",
			".#o##++#o##.",
			".####++####.",
			".#o##o##o##.",
			".##########.",
			".##......##.",
			"............",
			"............"
		);

		public static readonly GamePanelIcon Compass = new(
			"....####....",
			"..##oooo##..",
			".#oooooo+o#.",
			".#ooooo++o#.",
			"#ooooo++ooo#",
			"#oooo++oooo#",
			"#oooo##oooo#",
			"#ooo##ooooo#",
			".#o##ooooo#.",
			".#o#oooooo#.",
			"..##oooo##..",
			"....####...."
		);
	}
}
