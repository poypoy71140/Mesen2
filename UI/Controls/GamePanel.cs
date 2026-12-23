using Avalonia;
using Avalonia.Controls;
using Avalonia.Media;
using Avalonia.Threading;
using Mesen.Config;
using Mesen.Interop;
using System;
using System.Globalization;

namespace Mesen.Controls
{
	/// <summary>
	/// Content of the panels displayed on each side of a specific game (e.g: the inventory).
	/// Positions are in virtual pixels: panels are always 240 pixels wide.
	/// </summary>
	public abstract class GamePanelContent
	{
		public const double Width = 240;

		protected static readonly IBrush WhiteBrush = Solid(0xFFF6F4EE);
		protected static readonly IBrush GrayBrush = Solid(0xFFA5A3A0);
		protected static readonly IBrush RedBrush = Solid(0xFFD8282E);
		protected static readonly IBrush SlotBrush = Solid(0xFF17171A);
		protected static readonly IBrush DisabledBrush = Solid(0xFF303036);
		private static readonly IBrush CheckmarkBrush = Solid(0xFF43B049);

		private static readonly Typeface PixelFont = new(new FontFamily("avares://Mesen/Assets/Fonts#Press Start 2P"));

		/// <summary>Height required by the tallest panel</summary>
		public abstract double Height { get; }

		/// <summary>Reads the game's memory. Returns false when the panels can't be displayed (e.g: title screen)</summary>
		public abstract bool Update(out bool changed);

		/// <summary>Panels are redrawn more often during animations</summary>
		public virtual bool IsAnimating => false;

		public abstract void DrawLeft(DrawingContext context);
		public abstract void DrawRight(DrawingContext context);

		/// <summary>Returns the panels for the specified game, or null if the game is not supported</summary>
		public static GamePanelContent? Create(RomInfo romInfo)
		{
			if(ZeldaPanel.IsMatch(romInfo)) {
				return new ZeldaPanel();
			} else if(SmbPanel.IsMatch(romInfo)) {
				return new SmbPanel();
			} else if(Smb3Panel.IsMatch(romInfo)) {
				return new Smb3Panel();
			}
			return null;
		}

		/// <summary>Draws a line of text followed by a checkbox</summary>
		protected static void DrawCheckRow(DrawingContext context, Rect row, string label, double fontSize, bool isCurrent, bool isChecked)
		{
			if(isCurrent) {
				context.DrawRectangle(RedBrush, null, row, 6, 6);
			}

			IBrush brush = isCurrent || isChecked ? WhiteBrush : GrayBrush;
			Rect box = new(row.Right - 48, row.Center.Y - 14, 28, 28);
			DrawText(context, label, (row.X + box.X) / 2, row.Center.Y - fontSize / 2, fontSize, brush);
			context.DrawRectangle(brush, null, box, 3, 3);
			context.DrawRectangle(SlotBrush, null, box.Deflate(3), 1, 1);
			if(isChecked) {
				Pen pen = new(CheckmarkBrush, 6, lineCap: PenLineCap.Round);
				Point middle = new(box.X + 12, box.Bottom - 6);
				context.DrawLine(pen, new Point(box.X + 5, box.Y + 14), middle);
				context.DrawLine(pen, middle, new Point(box.Right + 2, box.Y - 1));
			}
		}

		protected static IBrush Solid(uint color)
		{
			return new SolidColorBrush(color).ToImmutable();
		}

		protected static void DrawText(DrawingContext context, string text, double centerX, double y, double size, IBrush brush)
		{
			FormattedText formattedText = new(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, PixelFont, size, brush);
			context.DrawText(formattedText, new Point(centerX - text.Length * size / 2, y));
		}
	}

	/// <summary>Displays the panels next to the game, in the space that isn't used by 4:3 games on a 16:9 screen</summary>
	public class GamePanel : Control
	{
		private const double MinSideWidth = 80;
		private const double Border = 4;

		private static readonly IBrush BackBrush = new SolidColorBrush(0xFF26262A).ToImmutable();
		private static readonly IBrush BorderBrush = new SolidColorBrush(0xFF9C1218).ToImmutable();

		private const int UpdateInterval = 100;
		private const int AnimationFrames = 3; //Per update

		private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(UpdateInterval) };
		private int _animationFrame;
		private GamePanelContent? _content;
		private string _romPath = "";
		private Size _gameSize;
		private bool _hasData;

		/// <summary>Called when the panels appear or disappear</summary>
		public event Action? ActiveChanged;

		public bool IsActive => _timer.IsEnabled && _hasData;

		public GamePanel()
		{
			ClipToBounds = true;
			IsHitTestVisible = false;
			_timer.Tick += (s, e) => OnTick();
		}

		public void Update(RomInfo romInfo, Size gameSize, bool visible)
		{
			if(_romPath != romInfo.RomPath) {
				_romPath = romInfo.RomPath;
				_content = GamePanelContent.Create(romInfo);
				_hasData = false;
			}

			//The name of this option is kept to preserve existing settings
			bool enabled = visible && _content != null && ConfigManager.Config.Video.AspectRatio == VideoAspectRatio.WidescreenZoom;
			enabled &= (Bounds.Width - gameSize.Width) / 2 >= MinSideWidth;

			if(_gameSize != gameSize || _timer.IsEnabled != enabled) {
				_gameSize = gameSize;
				_timer.IsEnabled = enabled;
				InvalidateVisual();
			}
		}

		protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
		{
			base.OnDetachedFromVisualTree(e);
			_timer.Stop();
		}

		private void OnTick()
		{
			if(_content!.IsAnimating) {
				InvalidateVisual();
				_animationFrame = (_animationFrame + 1) % AnimationFrames;
			} else {
				_animationFrame = 0;
			}

			if(_animationFrame == 0) {
				UpdateContent();
			}

			TimeSpan interval = TimeSpan.FromMilliseconds(_content.IsAnimating ? UpdateInterval / AnimationFrames : UpdateInterval);
			if(_timer.Interval != interval) {
				_timer.Interval = interval;
			}
		}

		private void UpdateContent()
		{
			bool hasData = _content!.Update(out bool changed);
			if(hasData != _hasData) {
				_hasData = hasData;
				InvalidateVisual();
				ActiveChanged?.Invoke();
			} else if(changed) {
				InvalidateVisual();
			}
		}

		public override void Render(DrawingContext context)
		{
			if(!IsActive || _content == null) {
				return;
			}

			double side = (Bounds.Width - _gameSize.Width) / 2;
			context.FillRectangle(BackBrush, new Rect(0, 0, side + 1, Bounds.Height));
			context.FillRectangle(BackBrush, new Rect(Bounds.Width - side - 1, 0, side + 1, Bounds.Height));

			double scale = Math.Min((side - Border * 2) / GamePanelContent.Width, Bounds.Height / _content.Height);
			double x = (side - Border - GamePanelContent.Width * scale) / 2;
			double y = (Bounds.Height - _content.Height * scale) / 2;

			using(context.PushTransform(Matrix.CreateScale(scale, scale) * Matrix.CreateTranslation(x, y))) {
				_content.DrawLeft(context);
			}
			using(context.PushTransform(Matrix.CreateScale(scale, scale) * Matrix.CreateTranslation(Bounds.Width - side + Border + x, y))) {
				_content.DrawRight(context);
			}

			context.FillRectangle(BorderBrush, new Rect(side - Border, 0, Border, Bounds.Height));
			context.FillRectangle(BorderBrush, new Rect(Bounds.Width - side, 0, Border, Bounds.Height));
		}
	}
}
