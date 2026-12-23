using Avalonia;
using Avalonia.Media;
using System;
using System.Collections.Generic;

namespace Mesen.Controls
{
	/// <summary>
	/// Pixel art icons (usually 12x12) for the panels displayed next to the game.
	/// #: main color, +: second color, o: white
	/// </summary>
	public class GamePanelIcon
	{
		private readonly List<(Rect Area, char Color)> _pixels = new();

		private readonly int _size;

		public GamePanelIcon(params string[] rows)
		{
			_size = rows.Length;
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
			Draw(context, area, color => color == '#' ? main : (color == '+' ? second : white));
		}

		public void Draw(DrawingContext context, Rect area, Func<char, IBrush> getBrush)
		{
			//Avoids visible lines between the pixels
			using DrawingContext.PushedState state = context.PushRenderOptions(new RenderOptions() { EdgeMode = EdgeMode.Aliased });
			double scale = Math.Min(area.Width, area.Height) / _size;
			using(context.PushTransform(Matrix.CreateScale(scale, scale) * Matrix.CreateTranslation(area.Center.X - _size * scale / 2, area.Center.Y - _size * scale / 2))) {
				foreach((Rect pixels, char color) in _pixels) {
					context.FillRectangle(getBrush(color), pixels);
				}
			}
		}

		public static readonly GamePanelIcon Heart = new(
			".##.##..",
			"#######.",
			"#######.",
			"#######.",
			"#######.",
			".#####..",
			"..###...",
			"...#...."
		);

		public static readonly GamePanelIcon Skull = new(
			"...######...",
			"..########..",
			".##########.",
			".##########.",
			".#+++##+++#.",
			".#+++##+++#.",
			".#+++##+++#.",
			".####++####.",
			"..########..",
			"...######...",
			"...#+##+#...",
			"...#+##+#..."
		);
	}
}
