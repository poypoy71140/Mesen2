using Avalonia;
using Avalonia.Controls;
using Avalonia.Input;
using Avalonia.Media;
using Avalonia.Media.Imaging;
using Avalonia.Threading;
using Mesen.Config;
using Mesen.Utilities;
using Mesen.ViewModels;
using Mesen.Windows;
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.Diagnostics;
using System.Globalization;

namespace Mesen.Controls
{
	/// <summary>
	/// Home screen inspired by mini consoles: a carousel of box art, 4 suspend points per game and a small menu,
	/// which can all be used with a gamepad, a keyboard or the mouse.
	/// 
	/// The screen is drawn using "virtual" pixels: it is always at least 720x720 virtual pixels, and gets scaled to fit the window.
	/// </summary>
	public class MiniNesView : Control
	{
		private const double MinSize = 720;
		private const double TopBarHeight = 100;
		private const double BottomBarHeight = 58;
		private const double PanelHeight = 218;
		private const double CardSpacing = 226;
		private const int SlotCount = MiniNesGame.SuspendPointCount + 1; //Last session + suspend points

		private enum Zone
		{
			Menu,
			Games,
			SuspendPoints,
			Display,
			Gamepad
		}

		private record MenuEntry(Geometry Icon, Func<string> Label, Action Action);
		private record DisplayMode(Func<string> Name, Func<string> Info, VideoFilterType Filter, VideoAspectRatio AspectRatio, int Scanlines);

		private static readonly IBrush BodyBrush = Solid(0xFFD9D6CE);
		private static readonly IBrush BodyShadeBrush = Solid(0xFFC4C0B6);
		private static readonly IBrush BackBrush = Solid(0xFFA9A59C);
		private static readonly IBrush BandBrush = Solid(0xFF8E8A81);
		private static readonly IBrush DarkBrush = Solid(0xFF242427);
		private static readonly IBrush PanelBrush = Solid(0xFF35353A);
		private static readonly IBrush SlotBrush = Solid(0xFF1A1A1C);
		private static readonly IBrush RedBrush = Solid(0xFFC4161C);
		private static readonly IBrush WhiteBrush = Solid(0xFFF6F4EE);
		private static readonly IBrush GrayTextBrush = Solid(0xFFA5A3A0);
		private static readonly IBrush EmptyDotBrush = Solid(0xFFCFCBC1);
		private static readonly IBrush ShadowBrush = Solid(0x50000000);
		private static readonly IBrush OverlayBrush = Solid(0xB0000000);

		private static readonly IBrush[] LabelBrushes = {
			Solid(0xFF2F6DB5), Solid(0xFF3C8C4E), Solid(0xFFB5762A), Solid(0xFF7A4BA3), Solid(0xFFB0413E), Solid(0xFF2B8A8E)
		};

		private static readonly Typeface PixelFont = new(new FontFamily("avares://Mesen/Assets/Fonts#Press Start 2P"));

		private static readonly DisplayMode[] DisplayModes = {
			new(() => MiniNesText.DisplayCrt, () => MiniNesText.DisplayCrtInfo, VideoFilterType.NtscBlargg, VideoAspectRatio.Standard, 20),
			new(() => MiniNesText.Display43, () => MiniNesText.Display43Info, VideoFilterType.None, VideoAspectRatio.Standard, 0),
			new(() => MiniNesText.DisplayWidescreen, () => MiniNesText.DisplayWidescreenInfo, VideoFilterType.None, VideoAspectRatio.WidescreenZoom, 0),
			new(() => MiniNesText.DisplayPixel, () => MiniNesText.DisplayPixelInfo, VideoFilterType.None, VideoAspectRatio.NoStretching, 0)
		};

		private readonly List<MenuEntry> _menu;
		private readonly DispatcherTimer _timer = new() { Interval = TimeSpan.FromMilliseconds(16) };
		private readonly Stopwatch _clock = Stopwatch.StartNew();
		private readonly MiniNesInput _input = new();
		private MiniNesGamepadSetup? _gamepadSetup;
		private bool _hadFocus = false;
		private readonly MiniNesImageCache _images;
		private readonly Dictionary<(string, double, IBrush), FormattedText> _textCache = new();

		//Clickable areas, updated each time the screen is drawn
		private readonly List<(Rect Area, Action Action)> _clickAreas = new();

		private MiniNesViewModel? _model;
		private List<MiniNesGame> _games = new();

		private Zone _zone = Zone.Games;
		private int _gameIndex = 0;
		private int _menuIndex = 0;
		private int _slotIndex = 0;
		private int _displayIndex = 0;

		//Animated values: position in the carousel, and visibility of the suspend points (0 to 1)
		private double _scrollPosition = 0;
		private double _panelPosition = 0;

		private bool _wasVisible = false;
		private long _lastTick = 0;
		private Action? _pendingLaunch;
		private int _overwriteSlot = -1;
		private string _message = "";
		private long _messageEnd = 0;

		private double _scale = 1;
		private double _width = MinSize;
		private double _height = MinSize;

		private MiniNesGame? SelectedGame => _gameIndex < _games.Count ? _games[_gameIndex] : null;

		//Only loop around when there are enough games to fill the screen without showing the same game twice
		private bool IsLooping => _games.Count >= Math.Ceiling(_width / CardSpacing) + 3;

		public MiniNesView()
		{
			Focusable = true;
			FocusAdorner = null;
			ClipToBounds = true;
			_images = new MiniNesImageCache(InvalidateVisual);
			_timer.Tick += OnTick;

			_menu = new() {
				new(MiniNesIcons.Display, () => MiniNesText.Display, OpenDisplayMenu),
				new(MiniNesIcons.Gamepad, () => MiniNesText.Gamepad, () => OpenGamepadSetup(1)),
				new(MiniNesIcons.Options, () => MiniNesText.Options, OpenOptions),
				new(MiniNesIcons.Language, () => MiniNesText.Language, ToggleLanguage),
				new(MiniNesIcons.Folder, () => MiniNesText.GameFolder, () => _model?.SelectGameFolder()),
				new(MiniNesIcons.Cartridge, () => MiniNesText.OpenGame, () => {
					if(ApplicationHelper.GetMainWindow() is MainWindow wnd) {
						new ShortcutHandler(wnd).ExecuteShortcut(Config.Shortcuts.EmulatorShortcut.OpenFile);
					}
				}),
				new(MiniNesIcons.Stopwatch, () => MiniNesText.Speedrun(ConfigManager.Config.Preferences.SpeedrunMode), ToggleSpeedrunMode),
				new(MiniNesIcons.Menu, () => MiniNesText.ClassicMenu, () => {
					MainWindowViewModel.Instance.ShowMenuOnHomeScreen = !MainWindowViewModel.Instance.ShowMenuOnHomeScreen;
				})
			};
		}

		private static IBrush Solid(uint color)
		{
			return new SolidColorBrush(color).ToImmutable();
		}

		protected override void OnAttachedToVisualTree(VisualTreeAttachmentEventArgs e)
		{
			base.OnAttachedToVisualTree(e);
			_timer.Start();
		}

		protected override void OnDetachedFromVisualTree(VisualTreeAttachmentEventArgs e)
		{
			base.OnDetachedFromVisualTree(e);
			_timer.Stop();
			_wasVisible = false;
		}

		protected override void OnDataContextChanged(EventArgs e)
		{
			base.OnDataContextChanged(e);
			if(_model != null) {
				_model.PropertyChanged -= OnModelChanged;
			}
			_model = DataContext as MiniNesViewModel;
			if(_model != null) {
				_model.PropertyChanged += OnModelChanged;
				UpdateGames();
			}
		}

		private void OnModelChanged(object? sender, PropertyChangedEventArgs e)
		{
			if(e.PropertyName == nameof(MiniNesViewModel.Games)) {
				UpdateGames();
			}
			InvalidateVisual();
		}

		private void UpdateGames()
		{
			_games = _model!.Games;
			_images.Clear(); //Screenshots may have changed since the last time

			_gameIndex = Math.Max(0, _games.FindIndex(g => g.Name == _model.SelectedGame));
			_scrollPosition = _gameIndex;
			_overwriteSlot = -1;
			if(_games.Count == 0 && _zone == Zone.SuspendPoints) {
				_zone = Zone.Games;
			}
			InvalidateVisual();
		}

		private void OnTick(object? sender, EventArgs e)
		{
			if(!IsEffectivelyVisible) {
				_wasVisible = false;
				_pendingLaunch = null;
				return;
			}

			if(!_wasVisible) {
				//Home screen was just opened
				_wasVisible = true;
				_zone = Zone.Games;
				_gamepadSetup = null;
				_hadFocus = false;
				_panelPosition = 0;
				_input.Reset();
				if(TopLevel.GetTopLevel(this) is Window { IsActive: true }) {
					Focus();
				}
				InvalidateVisual();
			}

			UpdateAnimations();

			if(!IsKeyboardFocusWithin) {
				_hadFocus = false;
				_pendingLaunch = null;
				_input.Reset();
				return;
			}

			if(!_hadFocus) {
				_hadFocus = true;
				MiniNesGamepadSetup.DetectGamepads();
			}

			if(_gamepadSetup != null) {
				UpdateGamepadSetup(_gamepadSetup);
				return;
			}

			foreach(MiniNesButton button in _input.Update()) {
				ProcessButton(button);
				InvalidateVisual();
			}

			if(_input.HasNewGamepad && _pendingLaunch == null) {
				OpenGamepadSetup(_input.NewGamepadPlayer);
				return;
			}

			if(_pendingLaunch != null && !_input.IsAnyKeyPressed) {
				//Start the game once all buttons are released, to prevent the game from receiving the button press
				Action launch = _pendingLaunch;
				_pendingLaunch = null;
				launch();
			}
		}

		private void UpdateAnimations()
		{
			long now = _clock.ElapsedMilliseconds;
			double elapsed = Math.Min(now - _lastTick, 100);
			_lastTick = now;

			bool changed = MoveTowards(ref _panelPosition, _zone == Zone.SuspendPoints ? 1 : 0, elapsed / 55);

			double target = _gameIndex;
			if(IsLooping) {
				//Use the shortest path
				double offset = (target - _scrollPosition) % _games.Count;
				if(offset > _games.Count / 2.0) {
					offset -= _games.Count;
				} else if(offset < -_games.Count / 2.0) {
					offset += _games.Count;
				}
				target = _scrollPosition + offset;
			}
			if(MoveTowards(ref _scrollPosition, target, elapsed / 75)) {
				changed = true;
			} else {
				_scrollPosition = _gameIndex;
			}

			if(_messageEnd != 0 && now >= _messageEnd) {
				_messageEnd = 0;
				_message = "";
				_overwriteSlot = -1;
				changed = true;
			}

			if(changed) {
				InvalidateVisual();
			}
		}

		private static bool MoveTowards(ref double value, double target, double speed)
		{
			if(value == target) {
				return false;
			}
			value += (target - value) * (1 - Math.Exp(-speed));
			if(Math.Abs(target - value) < 0.002) {
				value = target;
			}
			return true;
		}

		private void ShowMessage(string message)
		{
			_message = message;
			_messageEnd = _clock.ElapsedMilliseconds + 2500;
			InvalidateVisual();
		}

		#region Navigation

		private void ProcessButton(MiniNesButton button)
		{
			if(_pendingLaunch != null) {
				return;
			}

			switch(_zone) {
				case Zone.Menu: ProcessMenuButton(button); break;
				case Zone.Games: ProcessGameButton(button); break;
				case Zone.SuspendPoints: ProcessSuspendPointButton(button); break;
				case Zone.Display: ProcessDisplayButton(button); break;
			}
		}

		private void ProcessMenuButton(MiniNesButton button)
		{
			switch(button) {
				case MiniNesButton.Left: _menuIndex = (_menuIndex + _menu.Count - 1) % _menu.Count; break;
				case MiniNesButton.Right: _menuIndex = (_menuIndex + 1) % _menu.Count; break;
				case MiniNesButton.Down: case MiniNesButton.B: _zone = Zone.Games; break;
				case MiniNesButton.A: _pendingLaunch = _menu[_menuIndex].Action; break;
			}
		}

		private void ProcessGameButton(MiniNesButton button)
		{
			switch(button) {
				case MiniNesButton.Left: MoveSelection(-1); break;
				case MiniNesButton.Right: MoveSelection(1); break;
				case MiniNesButton.Up: _zone = Zone.Menu; break;
				case MiniNesButton.Down: OpenSuspendPoints(); break;
				case MiniNesButton.Select: ToggleSort(); break;
				case MiniNesButton.A:
					if(_games.Count == 0) {
						_pendingLaunch = () => _model?.SelectGameFolder();
					} else {
						_pendingLaunch = PlaySelectedGame;
					}
					break;
			}
		}

		private void ProcessSuspendPointButton(MiniNesButton button)
		{
			switch(button) {
				case MiniNesButton.Left: SelectSlot((_slotIndex + SlotCount - 1) % SlotCount); break;
				case MiniNesButton.Right: SelectSlot((_slotIndex + 1) % SlotCount); break;
				case MiniNesButton.Up: case MiniNesButton.B: CloseSuspendPoints(); break;
				case MiniNesButton.Select: StoreSession(); break;
				case MiniNesButton.A: _pendingLaunch = ResumeSelectedSlot; break;
			}
		}

		private void ProcessDisplayButton(MiniNesButton button)
		{
			switch(button) {
				case MiniNesButton.Up: _displayIndex = (_displayIndex + DisplayModes.Length) % (DisplayModes.Length + 1); break;
				case MiniNesButton.Down: _displayIndex = (_displayIndex + 1) % (DisplayModes.Length + 1); break;
				case MiniNesButton.B: _zone = Zone.Menu; break;
				case MiniNesButton.A: ApplyDisplayMode(_displayIndex); break;
			}
		}

		private void MoveSelection(int offset)
		{
			if(_games.Count > 0) {
				SelectGame(((_gameIndex + offset) % _games.Count + _games.Count) % _games.Count);
			}
		}

		private void SelectGame(int index)
		{
			_gameIndex = index;
			_overwriteSlot = -1;
			_model!.SelectedGame = _games[index].Name;
			InvalidateVisual();
		}

		private void ToggleSort()
		{
			_model?.ToggleSort();
			ShowMessage(ConfigManager.Config.Preferences.MiniNesSortByDate ? MiniNesText.SortByDate : MiniNesText.SortByName);
		}

		private void PlaySelectedGame()
		{
			if(SelectedGame is MiniNesGame game) {
				_model!.Play(game);
			}
		}

		private void OpenSuspendPoints()
		{
			if(SelectedGame != null) {
				_zone = Zone.SuspendPoints;
				_slotIndex = 0;
				_overwriteSlot = -1;
			}
		}

		private void CloseSuspendPoints()
		{
			_zone = Zone.Games;
			_overwriteSlot = -1;
		}

		private void SelectSlot(int index)
		{
			_slotIndex = index;
			_overwriteSlot = -1;
			InvalidateVisual();
		}

		private bool IsSlotUsed(MiniNesGame game, int slot)
		{
			return slot == 0 ? game.SessionFile != null : game.HasSuspendPoint(slot - 1);
		}

		private void ResumeSelectedSlot()
		{
			if(SelectedGame is not MiniNesGame game || !IsSlotUsed(game, _slotIndex)) {
				return;
			}

			if(_slotIndex == 0) {
				_model!.ResumeSession(game);
			} else {
				_model!.ResumeSuspendPoint(game, _slotIndex - 1);
			}
		}

		private void StoreSession()
		{
			if(SelectedGame is not MiniNesGame game) {
				return;
			}

			if(game.SessionFile == null) {
				ShowMessage(MiniNesText.NoSession);
				return;
			}

			if(_slotIndex == 0) {
				//Use the first empty slot
				for(int i = 0; i < MiniNesGame.SuspendPointCount && _slotIndex == 0; i++) {
					if(!game.HasSuspendPoint(i)) {
						_slotIndex = i + 1;
					}
				}
				if(_slotIndex == 0) {
					_slotIndex = 1;
				}
			}

			if(game.HasSuspendPoint(_slotIndex - 1) && _overwriteSlot != _slotIndex) {
				_overwriteSlot = _slotIndex;
				ShowMessage(MiniNesText.ConfirmOverwrite);
				return;
			}

			_overwriteSlot = -1;
			bool success = game.SaveSessionToSuspendPoint(_slotIndex - 1);
			_images.Invalidate(game.GetSuspendPointFile(_slotIndex - 1));
			ShowMessage(success ? MiniNesText.Saved(_slotIndex) : MiniNesText.SaveFailed);
		}

		private void OpenDisplayMenu()
		{
			_zone = Zone.Display;
			_displayIndex = Math.Max(0, GetActiveDisplayMode());
			InvalidateVisual();
		}

		private static int GetActiveDisplayMode()
		{
			VideoConfig cfg = ConfigManager.Config.Video;
			return Array.FindIndex(DisplayModes, m => m.Filter == cfg.VideoFilter && m.AspectRatio == cfg.AspectRatio);
		}

		private void ApplyDisplayMode(int index)
		{
			if(index == DisplayModes.Length) {
				//Last option: turn the frame on/off
				ConfigManager.Config.Preferences.MiniNesFrame = !ConfigManager.Config.Preferences.MiniNesFrame;
				ConfigManager.Config.Save();
				_displayIndex = index;
				InvalidateVisual();
				return;
			}

			DisplayMode mode = DisplayModes[index];
			VideoConfig cfg = ConfigManager.Config.Video;
			cfg.VideoFilter = mode.Filter;
			cfg.AspectRatio = mode.AspectRatio;
			cfg.ScanlineIntensity = mode.Scanlines;
			cfg.ApplyConfig();
			ConfigManager.Config.Save();

			_displayIndex = index;
			_zone = Zone.Menu;
			ShowMessage(mode.Name());
		}

		private void OpenGamepadSetup(int player)
		{
			_gamepadSetup = new MiniNesGamepadSetup(player);
			_zone = Zone.Gamepad;
			InvalidateVisual();
		}

		private void UpdateGamepadSetup(MiniNesGamepadSetup setup)
		{
			if(setup.Update()) {
				InvalidateVisual();
			}

			if(setup.Step == GamepadSetupStep.Done) {
				setup.Save();
				ShowMessage(MiniNesText.GamepadReady(setup.Player));
				CloseGamepadSetup();
			} else if(setup.IsCancelled) {
				CloseGamepadSetup();
			}
		}

		private void CloseGamepadSetup()
		{
			_gamepadSetup = null;
			_zone = Zone.Games;
			_input.Reset();
			InvalidateVisual();
		}

		private void OpenOptions()
		{
			if(ApplicationHelper.GetMainWindow() is MainWindow wnd) {
				MainWindowViewModel.Instance.MainMenu.OpenConfig(wnd, ConfigWindowTab.Input);
			}
		}

		private void ToggleLanguage()
		{
			ConfigManager.Config.Preferences.MiniNesLanguage = MiniNesText.IsFrench ? MiniNesLanguage.English : MiniNesLanguage.French;
			ConfigManager.Config.Save();
			InvalidateVisual();
		}

		private void ToggleSpeedrunMode()
		{
			PreferencesConfig cfg = ConfigManager.Config.Preferences;
			cfg.SpeedrunMode = !cfg.SpeedrunMode;
			cfg.ApplyConfig();
			ConfigManager.Config.Save();
			InvalidateVisual();
		}

		public void SetCover(string imageFile)
		{
			if(SelectedGame is not MiniNesGame game) {
				return;
			}

			try {
				//Make sure the file is a valid image first
				MiniNesImageCache.LoadImage(imageFile)?.Dispose();
				MiniNesLibrary.SetCover(game, imageFile);
				_images.Invalidate(game.CoverFile!);
				ShowMessage(MiniNesText.CoverSaved);
			} catch {
				ShowMessage(MiniNesText.CoverFailed);
			}
		}

		#endregion

		#region Mouse

		private Action? GetClickAction(Point position)
		{
			Point pos = position / _scale;
			for(int i = _clickAreas.Count - 1; i >= 0; i--) {
				if(_clickAreas[i].Area.Contains(pos)) {
					return _clickAreas[i].Action;
				}
			}
			return null;
		}

		protected override void OnPointerPressed(PointerPressedEventArgs e)
		{
			base.OnPointerPressed(e);
			Focus();
			if(e.GetCurrentPoint(this).Properties.IsLeftButtonPressed) {
				GetClickAction(e.GetPosition(this))?.Invoke();
				InvalidateVisual();
			}
			e.Handled = true;
		}

		protected override void OnPointerMoved(PointerEventArgs e)
		{
			base.OnPointerMoved(e);
			Cursor = GetClickAction(e.GetPosition(this)) != null ? new Cursor(StandardCursorType.Hand) : Cursor.Default;
		}

		protected override void OnPointerWheelChanged(PointerWheelEventArgs e)
		{
			base.OnPointerWheelChanged(e);
			if(_zone == Zone.Games || _zone == Zone.Menu) {
				_zone = Zone.Games;
				MoveSelection(e.Delta.Y > 0 || e.Delta.X > 0 ? -1 : 1);
			}
			e.Handled = true;
		}

		#endregion

		#region Drawing

		public override void Render(DrawingContext context)
		{
			if(Bounds.Width <= 0 || Bounds.Height <= 0) {
				return;
			}

			_scale = Math.Min(Bounds.Width, Bounds.Height) / MinSize;
			_width = Bounds.Width / _scale;
			_height = Bounds.Height / _scale;
			_clickAreas.Clear();

			using(context.PushTransform(Matrix.CreateScale(_scale, _scale))) {
				context.FillRectangle(BackBrush, new Rect(0, 0, _width, _height));

				if(_games.Count > 0) {
					DrawCarousel(context);
					DrawStrip(context);
					DrawSuspendPoints(context);
				} else {
					DrawEmptyScreen(context);
				}

				DrawBottomBar(context);
				DrawTopBar(context);

				if(_zone == Zone.Display) {
					DrawDisplayMenu(context);
				} else if(_gamepadSetup != null) {
					DrawGamepadSetup(context, _gamepadSetup);
				}
				if(_message.Length > 0) {
					DrawMessage(context);
				}
			}
		}

		private void DrawTopBar(DrawingContext context)
		{
			context.FillRectangle(BodyBrush, new Rect(0, 0, _width, TopBarHeight - 14));

			//Grooves
			context.FillRectangle(DarkBrush, new Rect(0, TopBarHeight - 14, _width, 14));
			context.FillRectangle(RedBrush, new Rect(0, TopBarHeight - 9, _width, 4));

			DrawText(context, "MESEN", 28, 24, 24, RedBrush);
			DrawText(context, "MINI", 28, 54, 14, DarkBrush);

			const double spacing = 68;
			double left = _width - 24 - _menu.Count * spacing;
			for(int i = 0; i < _menu.Count; i++) {
				Rect area = new(left + i * spacing, 6, spacing, 56);
				bool selected = i == _menuIndex && (_zone == Zone.Menu || _zone == Zone.Display);
				if(selected) {
					context.DrawRectangle(RedBrush, null, area.Deflate(new Thickness(8, 2)), 6, 6);
				}

				using(context.PushTransform(Matrix.CreateScale(3, 3) * Matrix.CreateTranslation(area.Center.X - 18, area.Center.Y - 18))) {
					context.DrawGeometry(selected ? WhiteBrush : DarkBrush, null, _menu[i].Icon);
				}

				if(selected) {
					string label = _menu[i].Label();
					double labelWidth = label.Length * 12;
					double x = Math.Min(area.Center.X - labelWidth / 2, _width - 24 - labelWidth);
					DrawText(context, label, x, 68, 12, DarkBrush);
				}

				int index = i;
				AddClickArea(area, () => {
					_zone = Zone.Menu;
					_menuIndex = index;
					_menu[index].Action();
				});
			}
		}

		private void DrawCarousel(DrawingContext context)
		{
			double extraHeight = _height - MinSize;
			double centerY = 290 + extraHeight * 0.42 - _panelPosition * 6;

			context.FillRectangle(BandBrush, new Rect(0, centerY - 100, _width, 200));

			//Draw the cards that are farther from the center first
			int center = (int)Math.Round(_scrollPosition);
			int range = (int)Math.Ceiling(_width / CardSpacing / 2) + 1;
			for(int distance = range; distance >= 0; distance--) {
				DrawCard(context, center - distance, centerY);
				if(distance > 0) {
					DrawCard(context, center + distance, centerY);
				}
			}

			if(_panelPosition < 0.5) {
				string title = Truncate(SelectedGame!.Title, (int)((_width - 60) / 20));
				DrawCenteredText(context, title, _width / 2, centerY + 184, 20, DarkBrush);
			}
		}

		private void DrawCard(DrawingContext context, int position, double centerY)
		{
			int index = position;
			if(IsLooping) {
				index = (position % _games.Count + _games.Count) % _games.Count;
			} else if(position < 0 || position >= _games.Count) {
				return;
			}

			MiniNesGame game = _games[index];
			bool selected = index == _gameIndex;

			//Cards get larger as they get closer to the center
			double offset = position - _scrollPosition;
			double focus = Math.Max(0, 1 - Math.Abs(offset));
			double width = 188 + 50 * focus;
			double height = 246 + 70 * focus;
			double x = _width / 2 + offset * CardSpacing + Math.Clamp(offset, -1, 1) * 16;
			Rect card = new(x - width / 2, centerY - height / 2, width, height);

			context.DrawRectangle(ShadowBrush, null, card.Translate(new Vector(6, 8)), 6, 6);
			if(selected) {
				bool active = _zone == Zone.Games || _zone == Zone.SuspendPoints;
				context.DrawRectangle(active ? RedBrush : DarkBrush, null, card.Inflate(7), 10, 10);
			}
			context.DrawRectangle(WhiteBrush, null, card, 5, 5);

			Rect art = new(card.X + 10, card.Y + 10, card.Width - 20, card.Height - 72);
			DrawArt(context, game, art);

			//Title (1 or 2 lines)
			List<string> lines = WrapText(game.Title, (int)((card.Width - 12) / 11), 2);
			double textY = art.Bottom + (lines.Count == 1 ? 16 : 9);
			foreach(string line in lines) {
				DrawCenteredText(context, line, x, textY, 11, DarkBrush);
				textY += 15;
			}

			for(int i = 0; i < MiniNesGame.SuspendPointCount; i++) {
				Rect dot = new(x - 34 + i * 18, card.Bottom - 18, 14, 10);
				context.FillRectangle(game.HasSuspendPoint(i) ? RedBrush : EmptyDotBrush, dot);
			}

			AddClickArea(card, () => {
				if(_zone != Zone.SuspendPoints && index == _gameIndex) {
					PlaySelectedGame();
				} else {
					_zone = Zone.Games;
					SelectGame(index);
				}
			});
		}

		private void DrawArt(DrawingContext context, MiniNesGame game, Rect area)
		{
			if(_images.Get(game.CoverFile ?? game.SessionFile) is Bitmap image) {
				context.FillRectangle(SlotBrush, area);
				DrawImage(context, image, area);
			} else {
				DrawCartridge(context, game, area);
			}
		}

		/// <summary>Draws a generic cartridge, used for games that have no box art and were never played</summary>
		private void DrawCartridge(DrawingContext context, MiniNesGame game, Rect area)
		{
			context.FillRectangle(BodyShadeBrush, area);

			double unit = Math.Min(area.Width / 24, area.Height / 26);
			Rect body = new(area.Center.X - unit * 10, area.Center.Y - unit * 11, unit * 20, unit * 22);
			context.FillRectangle(BandBrush, body);
			for(int i = 0; i < 4; i++) {
				context.FillRectangle(BackBrush, new Rect(body.X + unit, body.Y + unit * (1 + i * 1.5), unit * 4, unit * 0.8));
			}

			int hash = 0;
			foreach(char c in game.Name) {
				hash = (hash * 31 + c) & 0xFFFFFF;
			}

			Rect label = new(body.X + unit * 6, body.Y, unit * 13, unit * 17);
			context.FillRectangle(LabelBrushes[hash % LabelBrushes.Length], label);
			context.FillRectangle(WhiteBrush, new Rect(label.X, label.Bottom - unit * 2, label.Width, unit));

			if(area.Width > 100) {
				double fontSize = Math.Floor(unit * 1.3);
				double y = label.Y + unit;
				foreach(string line in WrapText(game.Title.ToUpper(), (int)(label.Width / fontSize), 5)) {
					DrawCenteredText(context, line, label.Center.X, y, fontSize, WhiteBrush);
					y += fontSize * 1.5;
				}
			}
		}

		/// <summary>Row of small images that shows the position in the list of games</summary>
		private void DrawStrip(DrawingContext context)
		{
			const double itemWidth = 44;
			const double itemHeight = 50;
			const double spacing = 50;

			double y = _height - BottomBarHeight - itemHeight - 26;
			int visibleCount = Math.Min(_games.Count, (int)((_width - 80) / spacing));
			int first = Math.Clamp(_gameIndex - visibleCount / 2, 0, _games.Count - visibleCount);
			double left = (_width - visibleCount * spacing) / 2;

			for(int i = 0; i < visibleCount; i++) {
				int index = first + i;
				Rect item = new(left + i * spacing + 3, y, itemWidth, itemHeight);
				if(index == _gameIndex) {
					item = item.Translate(new Vector(0, -6));
					context.FillRectangle(RedBrush, item.Inflate(4));
				}
				context.FillRectangle(WhiteBrush, item);
				DrawArt(context, _games[index], item.Deflate(2));

				if(_panelPosition == 0) {
					AddClickArea(item, () => {
						_zone = Zone.Games;
						SelectGame(index);
					});
				}
			}

			DrawText(context, (_gameIndex + 1) + "/" + _games.Count, 28, y + itemHeight + 8, 10, DarkBrush);
			string status = _model!.DownloadStatus;
			DrawText(context, status, _width - 28 - status.Length * 10, y + itemHeight + 8, 10, DarkBrush);
		}

		private void DrawSuspendPoints(DrawingContext context)
		{
			if(_panelPosition == 0) {
				return;
			}

			MiniNesGame game = SelectedGame!;
			double top = _height - BottomBarHeight - PanelHeight * _panelPosition;
			Rect panel = new(0, top, _width, PanelHeight);
			context.FillRectangle(PanelBrush, panel);
			context.FillRectangle(RedBrush, new Rect(0, top, _width, 4));
			DrawCenteredText(context, MiniNesText.SuspendPointList, _width / 2, top + 18, 14, WhiteBrush);
			AddClickArea(panel, () => { });

			const double gap = 14;
			double slotWidth = Math.Min(160, (_width - 48 - gap * (SlotCount - 1)) / SlotCount);
			double slotHeight = slotWidth * 0.86;
			double left = (_width - SlotCount * slotWidth - (SlotCount - 1) * gap) / 2;

			for(int i = 0; i < SlotCount; i++) {
				Rect slot = new(left + i * (slotWidth + gap), top + 46, slotWidth, slotHeight);
				if(i == _slotIndex) {
					context.DrawRectangle(RedBrush, null, slot.Inflate(5), 4, 4);
				}
				context.FillRectangle(SlotBrush, slot);

				if(IsSlotUsed(game, i)) {
					Bitmap? image = _images.Get(i == 0 ? game.SessionFile : game.GetSuspendPointFile(i - 1));
					if(image != null) {
						DrawImage(context, image, slot);
					}
				} else {
					DrawCenteredText(context, MiniNesText.Empty, slot.Center.X, slot.Center.Y - 6, 12, GrayTextBrush);
				}

				string label = i == 0 ? MiniNesText.LastSession : i.ToString();
				DrawCenteredText(context, label, slot.Center.X, slot.Bottom + 12, 11, i == _slotIndex ? WhiteBrush : GrayTextBrush);

				int index = i;
				AddClickArea(slot, () => {
					if(_slotIndex == index) {
						ResumeSelectedSlot();
					} else {
						SelectSlot(index);
					}
				});
			}
		}

		private void DrawBottomBar(DrawingContext context)
		{
			double top = _height - BottomBarHeight;
			context.FillRectangle(DarkBrush, new Rect(0, top, _width, BottomBarHeight));

			if(_zone == Zone.Gamepad) {
				return; //The popup shows its own buttons
			}

			List<(string Button, string Label, MiniNesButton Action)> hints = new();
			switch(_zone) {
				case Zone.Menu:
				case Zone.Display:
					hints.Add(("A", MiniNesText.Select, MiniNesButton.A));
					hints.Add(("B", MiniNesText.Back, MiniNesButton.B));
					break;

				case Zone.SuspendPoints:
					hints.Add(("A", MiniNesText.Resume, MiniNesButton.A));
					hints.Add(("SELECT", MiniNesText.StoreSession, MiniNesButton.Select));
					hints.Add(("B", MiniNesText.Back, MiniNesButton.B));
					break;

				default:
					if(_games.Count > 0) {
						hints.Add(("A", MiniNesText.Play, MiniNesButton.A));
						hints.Add(("\u2193", MiniNesText.SuspendPoints, MiniNesButton.Down));
						hints.Add(("SELECT", ConfigManager.Config.Preferences.MiniNesSortByDate ? MiniNesText.SortByName : MiniNesText.SortByDate, MiniNesButton.Select));
					} else {
						hints.Add(("A", MiniNesText.ChooseFolder, MiniNesButton.A));
					}
					hints.Add(("\u2191", MiniNesText.Menu, MiniNesButton.Up));
					break;
			}

			const double fontSize = 11;
			const double gap = 26;
			double totalWidth = -gap;
			foreach((string button, string label, _) in hints) {
				totalWidth += GetButtonWidth(button) + 8 + label.Length * fontSize + gap;
			}

			double x = (_width - totalWidth) / 2;
			foreach((string button, string label, MiniNesButton action) in hints) {
				double buttonWidth = GetButtonWidth(button);
				Rect buttonRect = new(x, top + 16, buttonWidth, 26);
				context.DrawRectangle(button == "A" || button == "B" ? RedBrush : PanelBrush, null, buttonRect, 13, 13);
				DrawCenteredText(context, button, buttonRect.Center.X, top + 24, fontSize, WhiteBrush);
				DrawText(context, label, x + buttonWidth + 8, top + 24, fontSize, WhiteBrush);

				double width = buttonWidth + 8 + label.Length * fontSize;
				AddClickArea(new Rect(x - 6, top, width + 12, BottomBarHeight), () => {
					ProcessButton(action);
				});
				x += width + gap;
			}

			static double GetButtonWidth(string button) => button.Length == 1 ? 26 : button.Length * fontSize + 20;
		}

		private void DrawEmptyScreen(DrawingContext context)
		{
			double centerY = _height / 2;
			context.FillRectangle(BandBrush, new Rect(0, centerY - 100, _width, 200));
			if(_model == null || _model.IsLoading) {
				DrawCenteredText(context, MiniNesText.Loading, _width / 2, centerY - 8, 16, WhiteBrush);
				return;
			}

			DrawCenteredText(context, MiniNesText.NoGames, _width / 2, centerY - 60, 22, WhiteBrush);
			double y = centerY - 10;
			foreach(string line in WrapText(MiniNesText.NoGamesInfo, (int)((_width - 60) / 13), 3)) {
				DrawCenteredText(context, line, _width / 2, y, 13, WhiteBrush);
				y += 22;
			}
			AddClickArea(new Rect(0, centerY - 100, _width, 200), () => _model.SelectGameFolder());
		}

		private void DrawDisplayMenu(DrawingContext context)
		{
			Rect screen = new(0, 0, _width, _height - BottomBarHeight);
			context.FillRectangle(OverlayBrush, screen);
			AddClickArea(screen, () => _zone = Zone.Menu);

			Rect box = new(_width / 2 - 260, _height / 2 - 225, 520, 460);
			context.DrawRectangle(BodyBrush, null, box, 8, 8);
			AddClickArea(box, () => { });
			DrawCenteredText(context, MiniNesText.Display, box.Center.X, box.Y + 24, 18, RedBrush);

			int activeMode = GetActiveDisplayMode();
			for(int i = 0; i <= DisplayModes.Length; i++) {
				bool isFrameOption = i == DisplayModes.Length;
				bool frameEnabled = ConfigManager.Config.Preferences.MiniNesFrame;
				string name = isFrameOption ? MiniNesText.Frame : DisplayModes[i].Name();
				string info = isFrameOption ? MiniNesText.FrameInfo(frameEnabled) : DisplayModes[i].Info();
				bool enabled = isFrameOption ? frameEnabled : i == activeMode;

				Rect item = new(box.X + 24, box.Y + 58 + i * 76 + (isFrameOption ? 12 : 0), box.Width - 48, 66);
				bool selected = i == _displayIndex;
				context.DrawRectangle(selected ? RedBrush : WhiteBrush, null, item, 6, 6);

				//Filled when the option is active
				Rect mark = new(item.X + 20, item.Center.Y - 9, 18, 18);
				context.FillRectangle(selected ? WhiteBrush : DarkBrush, mark);
				if(!enabled) {
					context.FillRectangle(selected ? RedBrush : WhiteBrush, mark.Deflate(4));
				}

				DrawText(context, name, item.X + 58, item.Y + 15, 15, selected ? WhiteBrush : DarkBrush);
				DrawText(context, info, item.X + 58, item.Y + 41, 11, selected ? WhiteBrush : BandBrush);

				int index = i;
				AddClickArea(item, () => ApplyDisplayMode(index));
			}
		}

		private void DrawGamepadSetup(DrawingContext context, MiniNesGamepadSetup setup)
		{
			Rect screen = new(0, 0, _width, _height);
			context.FillRectangle(OverlayBrush, screen);
			AddClickArea(screen, () => { });

			Rect box = new(_width / 2 - 300, _height / 2 - 240, 600, 480);
			context.DrawRectangle(BodyBrush, null, box, 8, 8);
			DrawCenteredText(context, MiniNesText.Gamepad, box.Center.X, box.Y + 24, 18, RedBrush);

			for(int i = 1; i <= 2; i++) {
				int player = i;
				DrawPopupButton(context, MiniNesText.GamepadPlayer(i), new Rect(box.Center.X + (i == 1 ? -190 : 10), box.Y + 58, 180, 34), setup.Player == i, () => setup.Player = player);
			}

			//Gamepad, with the requested button in red
			Rect pad = new(box.X + 80, box.Y + 112, box.Width - 160, 176);
			context.DrawRectangle(BodyShadeBrush, null, pad, 6, 6);
			context.DrawRectangle(DarkBrush, null, pad.Deflate(new Thickness(12, 26, 12, 12)), 4, 4);

			IBrush GetBrush(GamepadSetupStep step) => setup.Step == step ? RedBrush : BandBrush;
			void DrawKey(GamepadSetupStep step, Rect area) => context.DrawRectangle(GetBrush(step), null, area, 3, 3);

			Point cross = new(pad.X + 84, pad.Center.Y + 8);
			context.FillRectangle(BandBrush, new Rect(cross.X - 14, cross.Y - 14, 28, 28));
			DrawKey(GamepadSetupStep.Up, new Rect(cross.X - 14, cross.Y - 44, 28, 30));
			DrawKey(GamepadSetupStep.Down, new Rect(cross.X - 14, cross.Y + 14, 28, 30));
			DrawKey(GamepadSetupStep.Left, new Rect(cross.X - 44, cross.Y - 14, 30, 28));
			DrawKey(GamepadSetupStep.Right, new Rect(cross.X + 14, cross.Y - 14, 30, 28));

			DrawKey(GamepadSetupStep.Select, new Rect(pad.X + 160, cross.Y + 8, 44, 16));
			DrawKey(GamepadSetupStep.Start, new Rect(pad.X + 216, cross.Y + 8, 44, 16));
			context.DrawEllipse(GetBrush(GamepadSetupStep.B), null, new Point(pad.X + 318, cross.Y + 10), 26, 26);
			context.DrawEllipse(GetBrush(GamepadSetupStep.A), null, new Point(pad.X + 382, cross.Y + 10), 26, 26);
			DrawCenteredText(context, "B", pad.X + 318, cross.Y + 4, 14, WhiteBrush);
			DrawCenteredText(context, "A", pad.X + 382, cross.Y + 4, 14, WhiteBrush);

			if(setup.HasExtraButtons || setup.Step == GamepadSetupStep.X) {
				context.DrawEllipse(GetBrush(GamepadSetupStep.Y), null, new Point(pad.X + 318, cross.Y - 38), 18, 18);
				context.DrawEllipse(GetBrush(GamepadSetupStep.X), null, new Point(pad.X + 382, cross.Y - 38), 18, 18);
				DrawCenteredText(context, "Y", pad.X + 318, cross.Y - 43, 12, WhiteBrush);
				DrawCenteredText(context, "X", pad.X + 382, cross.Y - 43, 12, WhiteBrush);
			}

			//Shoulder buttons (these can be used for the home screen if the console doesn't need them)
			bool useShoulderButtons = setup.Step == GamepadSetupStep.Home && !setup.HasExtraButtons;
			DrawKey(useShoulderButtons ? GamepadSetupStep.Home : GamepadSetupStep.L, new Rect(pad.X + 40, pad.Y + 7, 70, 13));
			DrawKey(useShoulderButtons ? GamepadSetupStep.Home : GamepadSetupStep.R, new Rect(pad.Right - 110, pad.Y + 7, 70, 13));

			DrawCenteredText(context, MiniNesText.GamepadPress, box.Center.X, box.Y + 310, 13, DarkBrush);
			DrawCenteredText(context, MiniNesText.GamepadStep(setup), box.Center.X, box.Y + 338, 24, RedBrush);

			string info = setup.Error;
			if(info.Length == 0 && setup.CanSkip) {
				info = setup.Step == GamepadSetupStep.Home ? MiniNesText.GamepadHomeInfo : MiniNesText.GamepadSkipInfo;
			}
			DrawCenteredText(context, info, box.Center.X, box.Y + 380, 12, DarkBrush);

			DrawPopupButton(context, MiniNesText.Cancel, new Rect(box.Center.X + (setup.CanSkip ? -190 : -90), box.Y + 418, 180, 38), false, CloseGamepadSetup);
			if(setup.CanSkip) {
				DrawPopupButton(context, MiniNesText.Skip, new Rect(box.Center.X + 10, box.Y + 418, 180, 38), false, setup.Skip);
			}
		}

		private void DrawPopupButton(DrawingContext context, string label, Rect area, bool selected, Action action)
		{
			context.DrawRectangle(selected ? RedBrush : WhiteBrush, null, area, 6, 6);
			DrawCenteredText(context, label, area.Center.X, area.Center.Y - 6, 12, selected ? WhiteBrush : DarkBrush);
			AddClickArea(area, action);
		}

		private void DrawMessage(DrawingContext context)
		{
			double width = _message.Length * 14 + 48;
			Rect box = new((_width - width) / 2, TopBarHeight + 14, width, 44);
			context.DrawRectangle(DarkBrush, null, box, 22, 22);
			DrawCenteredText(context, _message, box.Center.X, box.Y + 15, 14, WhiteBrush);
		}

		private void AddClickArea(Rect area, Action action)
		{
			_clickAreas.Add((area, action));
		}

		/// <summary>Draws the image as large as possible, without changing its aspect ratio</summary>
		private static void DrawImage(DrawingContext context, Bitmap image, Rect area)
		{
			double scale = Math.Min(area.Width / image.Size.Width, area.Height / image.Size.Height);
			Size size = image.Size * scale;
			context.DrawImage(image, new Rect(image.Size), area.CenterRect(new Rect(size)));
		}

		private void DrawCenteredText(DrawingContext context, string text, double centerX, double y, double size, IBrush brush)
		{
			//All characters have the same width, which is equal to the font size
			DrawText(context, text, centerX - text.Length * size / 2, y, size, brush);
		}

		private void DrawText(DrawingContext context, string text, double x, double y, double size, IBrush brush)
		{
			(string, double, IBrush) key = (text, size, brush);
			if(!_textCache.TryGetValue(key, out FormattedText? formattedText)) {
				if(_textCache.Count > 500) {
					_textCache.Clear();
				}
				formattedText = new FormattedText(text, CultureInfo.InvariantCulture, FlowDirection.LeftToRight, PixelFont, size, brush);
				_textCache[key] = formattedText;
			}
			context.DrawText(formattedText, new Point(x, y));
		}

		private static string Truncate(string text, int maxLength)
		{
			return text.Length <= maxLength ? text : text.Substring(0, Math.Max(1, maxLength - 3)).TrimEnd() + "...";
		}

		private static List<string> WrapText(string text, int maxLength, int maxLines)
		{
			List<string> lines = new();
			string line = "";
			foreach(string word in text.Split(' ', StringSplitOptions.RemoveEmptyEntries)) {
				if(line.Length > 0 && line.Length + 1 + word.Length > maxLength) {
					lines.Add(line);
					line = word;
				} else {
					line = line.Length > 0 ? line + " " + word : word;
				}
			}
			lines.Add(line);

			if(lines.Count > maxLines) {
				lines[maxLines - 1] += "...";
				lines.RemoveRange(maxLines, lines.Count - maxLines);
			}
			for(int i = 0; i < lines.Count; i++) {
				lines[i] = Truncate(lines[i], maxLength);
			}
			return lines;
		}

		#endregion
	}
}
