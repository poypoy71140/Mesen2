using Avalonia;
using Avalonia.Media;
using Mesen.Config;
using System;

namespace Mesen.Controls
{
	/// <summary>
	/// Picture made of one or several 8x16 sprites.
	/// The pixels always come from the memory of the game that is running.
	/// </summary>
	public class NesSprite
	{
		public const int TileSize = 32;

		private const double PixelRatio = 1.25; //Pixels are wider than they are tall when the game is displayed in 4:3

		private readonly byte[,] _pixels;
		private readonly int _width;
		private readonly int _height;

		/// <param name="data">Contains the 2 tiles used by the sprite, at the specified offset</param>
		/// <param name="mirrored">The sprite is the left half of a symmetrical 16x16 picture</param>
		public NesSprite(byte[] data, int offset, bool mirrored, bool flipped = false)
		{
			_width = mirrored ? 16 : 8;
			_height = 16;
			_pixels = new byte[_width, _height];
			LoadSprite(data, offset, 0, flipped);
			if(mirrored) {
				LoadSprite(data, offset, 8, !flipped);
			}
		}

		/// <summary>16x16 picture that uses a different sprite for each half</summary>
		public NesSprite(byte[] data, int leftOffset, int rightOffset)
		{
			_width = 16;
			_height = 16;
			_pixels = new byte[_width, _height];
			LoadSprite(data, leftOffset, 0, false);
			LoadSprite(data, rightOffset, 8, false);
		}

		private void LoadSprite(byte[] data, int offset, int left, bool flipped)
		{
			for(int y = 0; y < 16; y++) {
				int row = offset + (y / 8) * 16 + (y % 8);
				for(int x = 0; x < 8; x++) {
					int bit = flipped ? x : 7 - x;
					_pixels[left + x, y] = (byte)(((data[row] >> bit) & 1) | (((data[row + 8] >> bit) & 1) << 1));
				}
			}
		}

		/// <summary>Color number (0 to 3, 0 is transparent)</summary>
		public byte this[int x, int y] => _pixels[x, y];

		/// <summary>Draws the sprite at the center of the area. 8x16 and 16x16 sprites have the same scale</summary>
		/// <param name="outlined">Adds a black outline, to keep the sprite visible on any background</param>
		public void Draw(DrawingContext context, Rect area, IBrush[] colors, bool outlined = false)
		{
			double height = Math.Min(area.Height / _height, area.Width / (Math.Max(16, _width) * PixelRatio));
			double width = height * PixelRatio;
			Matrix transform = Matrix.CreateScale(width, height) * Matrix.CreateTranslation(area.Center.X - _width * width / 2, area.Center.Y - _height * height / 2);

			//Avoids visible lines between the pixels
			using DrawingContext.PushedState options = context.PushRenderOptions(new RenderOptions() { EdgeMode = EdgeMode.Aliased });
			using DrawingContext.PushedState state = context.PushTransform(transform);
			if(outlined) {
				DrawPixels(context, 1, _ => Brushes.Black);
			}
			DrawPixels(context, 0, color => colors[color - 1]);
		}

		private void DrawPixels(DrawingContext context, double outline, Func<int, IBrush> getBrush)
		{
			for(int y = 0; y < _height; y++) {
				for(int x = 0; x < _width; x++) {
					int color = _pixels[x, y];
					int start = x;
					while(x + 1 < _width && _pixels[x + 1, y] == color) {
						x++;
					}
					if(color != 0) {
						context.FillRectangle(getBrush(color), new Rect(start, y, x - start + 1, 1).Inflate(outline));
					}
				}
			}
		}

		/// <summary>Returns the brush for a color of the NES palette (0x00 to 0x3F)</summary>
		public static IBrush GetBrush(int color)
		{
			return new SolidColorBrush(ConfigManager.Config.Nes.UserPalette[color & 0x3F]).ToImmutable();
		}
	}
}
