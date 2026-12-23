using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Mesen.Config;
using System;

namespace Mesen.Controls
{
	/// <summary>
	/// Decorative frame that fills the unused space on each side of the game (e.g 4:3 games on a 16:9 screen).
	/// The left and right sides look like the matching parts of a gamepad.
	/// </summary>
	public class MiniNesFrame : Control
	{
		private const double MinSideWidth = 40;

		private static readonly IBrush BackBrush = Solid(0xFF26262A);
		private static readonly IBrush GrooveBrush = Solid(0xFF1B1B1E);
		private static readonly IBrush LightBrush = Solid(0xFF3A3A40);
		private static readonly IBrush RedBrush = Solid(0xFF9C1218);
		private static readonly IBrush RedLightBrush = Solid(0xFFC4161C);
		private static readonly IBrush BlackBrush = Solid(0xFF000000);

		private Size _gameSize;

		public MiniNesFrame()
		{
			ClipToBounds = true;
			IsHitTestVisible = false;
		}

		private static IBrush Solid(uint color)
		{
			return new SolidColorBrush(color).ToImmutable();
		}

		public void Update(Size gameSize, bool visible)
		{
			PreferencesConfig cfg = ConfigManager.Config.Preferences;
			Size size = visible && cfg.MiniNesInterface && cfg.MiniNesFrame ? gameSize : default;
			if(size != _gameSize) {
				_gameSize = size;
				InvalidateVisual();
			}
		}

		public override void Render(DrawingContext context)
		{
			double side = (Bounds.Width - _gameSize.Width) / 2;
			if(_gameSize == default || side < MinSideWidth) {
				return;
			}

			double height = Bounds.Height;
			context.FillRectangle(BackBrush, new Rect(Bounds.Size));

			//Grooves at the top and bottom
			double unit = height / 100;
			for(int i = 0; i < 6; i++) {
				context.FillRectangle(GrooveBrush, new Rect(0, unit * (4 + i * 2.4), Bounds.Width, unit));
				context.FillRectangle(GrooveBrush, new Rect(0, height - unit * (5 + i * 2.4), Bounds.Width, unit));
			}

			//Red line and black border around the game
			Rect game = new Rect(Bounds.Size).CenterRect(new Rect(_gameSize));
			double border = Math.Min(unit * 1.2, side / 6);
			context.FillRectangle(RedBrush, new Rect(game.X - border * 2, 0, game.Width + border * 4, height));
			context.FillRectangle(BlackBrush, new Rect(game.X - border * 1.4, 0, game.Width + border * 2.8, height));

			double freeWidth = side - border * 2;
			DrawDirectionalPad(context, new Point(freeWidth / 2, height / 2), freeWidth * 0.62);
			DrawButtons(context, new Point(Bounds.Width - freeWidth / 2, height / 2), freeWidth * 0.36);
		}

		private static void DrawDirectionalPad(DrawingContext context, Point center, double size)
		{
			double third = size / 3;
			context.DrawEllipse(GrooveBrush, null, center, size * 0.68, size * 0.68);
			context.DrawRectangle(LightBrush, null, new Rect(center.X - size / 2, center.Y - third / 2, size, third), 4, 4);
			context.DrawRectangle(LightBrush, null, new Rect(center.X - third / 2, center.Y - size / 2, third, size), 4, 4);
			context.DrawEllipse(BackBrush, null, center, third * 0.3, third * 0.3);
		}

		private static void DrawButtons(DrawingContext context, Point center, double size)
		{
			//Placed diagonally to fit in narrow spaces
			foreach(int direction in new[] { -1, 1 }) {
				Point button = new(center.X + direction * size * 0.62, center.Y - direction * size * 0.62);
				context.DrawRectangle(GrooveBrush, null, new Rect(button.X - size * 0.66, button.Y - size * 0.66, size * 1.32, size * 1.32), size * 0.2, size * 0.2);
				context.DrawEllipse(RedBrush, null, button, size / 2, size / 2);
				context.DrawEllipse(RedLightBrush, null, button - new Point(size * 0.04, size * 0.05), size * 0.4, size * 0.4);
			}
		}
	}
}
