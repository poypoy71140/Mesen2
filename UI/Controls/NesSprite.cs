using Avalonia;
using Avalonia.Media;
using Mesen.Config;
using System;

namespace Mesen.Controls
{
	/// <summary>
	/// 8x16 sprite, or 16x16 when its left half is also used (mirrored) for the right half.
	/// The pixels always come from the memory of the game that is running.
	/// </summary>
	public class NesSprite
	{
		public const int TileSize = 32;

		private const int Rows = 16;
		private const double PixelRatio = 1.25; //Pixels are wider than they are tall when the game is displayed in 4:3

		private readonly byte[] _pixels = new byte[8 * Rows];
		private readonly NesSprite? _rightHalf;
		private readonly bool _mirrored;

		/// <param name="rightHalf">16x16 sprites that are not symmetrical use another 8x16 sprite for the right half</param>
		/// <param name="data">Contains the 2 tiles used by the sprite, at the specified offset</param>
		public NesSprite(byte[] data, int offset, bool mirrored, bool flipped = false, NesSprite? rightHalf = null)
		{
			_mirrored = mirrored;
			_rightHalf = rightHalf;
			for(int y = 0; y < Rows; y++) {
				int row = offset + (y / 8) * 16 + (y % 8);
				for(int x = 0; x < 8; x++) {
					int bit = flipped ? x : 7 - x;
					_pixels[y * 8 + x] = (byte)(((data[row] >> bit) & 1) | (((data[row + 8] >> bit) & 1) << 1));
				}
			}
		}

		/// <summary>Color number (0 to 3, 0 is transparent)</summary>
		public byte this[int x, int y] => _pixels[y * 8 + x];

		/// <summary>Draws the sprite at the center of the area. Sprites have the same scale, no matter their width</summary>
		public void Draw(DrawingContext context, Rect area, IBrush[] colors)
		{
			double height = Math.Min(area.Height / Rows, area.Width / (16 * PixelRatio));
			double width = height * PixelRatio;
			int columns = _mirrored || _rightHalf != null ? 16 : 8;
			Matrix transform = Matrix.CreateScale(width, height) * Matrix.CreateTranslation(area.Center.X - columns * width / 2, area.Center.Y - Rows * height / 2);

			//Avoids visible lines between the pixels
			using DrawingContext.PushedState options = context.PushRenderOptions(new RenderOptions() { EdgeMode = EdgeMode.Aliased });
			using DrawingContext.PushedState state = context.PushTransform(transform);
			for(int y = 0; y < Rows; y++) {
				for(int x = 0; x < columns; x++) {
					int color = GetColor(x, y);
					int start = x;
					while(x + 1 < columns && GetColor(x + 1, y) == color) {
						x++;
					}
					if(color != 0) {
						context.FillRectangle(colors[color - 1], new Rect(start, y, x - start + 1, 1));
					}
				}
			}
		}

		private int GetColor(int x, int y)
		{
			if(x < 8) {
				return this[x, y];
			}
			return _rightHalf != null ? _rightHalf[x - 8, y] : this[15 - x, y];
		}

		/// <summary>Returns the brush for a color of the NES palette (0x00 to 0x3F)</summary>
		public static IBrush GetBrush(int color)
		{
			return new SolidColorBrush(ConfigManager.Config.Nes.UserPalette[color & 0x3F]).ToImmutable();
		}
	}
}
