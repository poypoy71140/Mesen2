using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Platform;
using Avalonia.Threading;
using Mesen.Config;
using Mesen.Interop;
using System;

namespace Mesen.Controls
{
	/// <summary>
	/// Fills the unused space on each side of the game with a blurry reflection of the game's picture, updated in real time.
	/// This fills a 16:9 screen without stretching or cropping the game.
	/// </summary>
	public class MiniNesSideFill : Control
	{
		//Size of the thumbnail returned by the core - a low resolution is enough (and very fast) because the result is blurry
		private const int SourceWidth = 64;
		private const int SourceHeight = 48;

		//Skip the first pixels, the edges of the picture often contain glitches on the NES
		private const int SkippedColumns = 2;
		private const int BlurRadius = 2;

		private const double MinSideWidth = 10;

		private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(33) };
		private readonly UInt32[] _source = new UInt32[SourceWidth * SourceHeight];
		private readonly float[] _average = new float[SourceWidth * SourceHeight * 3];
		private readonly float[] _blurBuffer = new float[SourceWidth * SourceHeight * 3];
		private readonly float[] _blurred = new float[SourceWidth * SourceHeight * 3];

		private WriteableBitmap? _left;
		private WriteableBitmap? _right;
		private Size _gameSize;
		private bool _hasPicture;

		public MiniNesSideFill()
		{
			ClipToBounds = true;
			IsHitTestVisible = false;
			RenderOptions.SetBitmapInterpolationMode(this, BitmapInterpolationMode.HighQuality);
			_timer.Tick += (s, e) => UpdatePicture();
		}

		public static bool IsEnabledInConfig => ConfigManager.Config.Video.AspectRatio == VideoAspectRatio.WidescreenZoom;

		public void Update(Size gameSize, bool visible)
		{
			Size size = visible && IsEnabledInConfig ? gameSize : default;
			if(size != _gameSize) {
				_gameSize = size;
				InvalidateVisual();
			}

			bool active = size != default && (Bounds.Width - size.Width) / 2 >= MinSideWidth;
			if(active != _timer.IsEnabled) {
				_timer.IsEnabled = active;
				_hasPicture = false;
				InvalidateVisual();
			}
		}

		protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
		{
			base.OnDetachedFromVisualTree(e);
			_timer.Stop();
		}

		private void UpdatePicture()
		{
			if(!EmuApi.GetFrameThumbnail(_source, SourceWidth, SourceHeight)) {
				//No new frame since the last call
				return;
			}

			//Mix with the previous pictures to avoid distracting flashes on the sides
			float weight = _hasPicture ? 0.4f : 1;
			for(int i = 0; i < _source.Length; i++) {
				UInt32 color = _source[i];
				for(int c = 0; c < 3; c++) {
					float value = (color >> (c * 8)) & 0xFF;
					_average[i * 3 + c] += (value - _average[i * 3 + c]) * weight;
				}
			}
			_hasPicture = true;

			Blur(_average, _blurBuffer, SourceWidth, SourceHeight, 3, SourceWidth * 3);
			Blur(_blurBuffer, _blurred, SourceHeight, SourceWidth, SourceWidth * 3, 3);

			//Only create the part of the reflection that's needed to fill the sides
			double side = (Bounds.Width - _gameSize.Width) / 2;
			int columns = Math.Clamp((int)Math.Ceiling(side / _gameSize.Width * SourceWidth), 2, SourceWidth - SkippedColumns);
			UpdateSide(ref _left, columns, true);
			UpdateSide(ref _right, columns, false);
			InvalidateVisual();
		}

		private static void Blur(float[] input, float[] output, int length, int lineCount, int step, int lineStep)
		{
			for(int line = 0; line < lineCount; line++) {
				for(int i = 0; i < length; i++) {
					for(int c = 0; c < 3; c++) {
						float sum = 0;
						for(int j = -BlurRadius; j <= BlurRadius; j++) {
							sum += input[line * lineStep + Math.Clamp(i + j, 0, length - 1) * step + c];
						}
						output[line * lineStep + i * step + c] = sum / (BlurRadius * 2 + 1);
					}
				}
			}
		}

		private unsafe void UpdateSide(ref WriteableBitmap? bitmap, int columns, bool isLeft)
		{
			if(bitmap == null || bitmap.PixelSize.Width != columns) {
				bitmap?.Dispose();
				bitmap = new WriteableBitmap(new PixelSize(columns, SourceHeight), new Vector(96, 96), PixelFormat.Bgra8888, AlphaFormat.Opaque);
			}

			using ILockedFramebuffer buffer = bitmap.Lock();
			for(int distance = 0; distance < columns; distance++) {
				int source = SkippedColumns + distance;
				if(!isLeft) {
					source = SourceWidth - 1 - source;
				}
				int target = isLeft ? columns - 1 - distance : distance;

				//Darker than the game, to keep the focus on it
				float brightness = 0.85f - 0.4f * distance / columns;
				for(int y = 0; y < SourceHeight; y++) {
					int index = (y * SourceWidth + source) * 3;
					UInt32 b = (UInt32)(_blurred[index] * brightness);
					UInt32 g = (UInt32)(_blurred[index + 1] * brightness);
					UInt32 r = (UInt32)(_blurred[index + 2] * brightness);
					((UInt32*)(buffer.Address + y * buffer.RowBytes))[target] = 0xFF000000 | (r << 16) | (g << 8) | b;
				}
			}
		}

		public override void Render(DrawingContext context)
		{
			double side = (Bounds.Width - _gameSize.Width) / 2;
			if(!_hasPicture || _gameSize == default || side < MinSideWidth || _left == null || _right == null) {
				return;
			}

			//Extend the picture slightly under the game to avoid gaps caused by rounding
			double top = (Bounds.Height - _gameSize.Height) / 2;
			Rect left = new(0, top, side + 1, _gameSize.Height);
			context.DrawImage(_left, new Rect(_left.Size), left);
			context.DrawImage(_right, new Rect(_right.Size), left.WithX(Bounds.Width - side - 1));
		}
	}
}
