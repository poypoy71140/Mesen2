using Avalonia;
using Avalonia.Media;
using Mesen.Interop;
using System;
using System.Collections.Generic;
using System.Linq;

namespace Mesen.Controls
{
	/// <summary>
	/// Map of the current dungeon in The Legend of Zelda: rooms appear once they are visited, like in the game's menu.
	/// Rooms are numbered from 0 to 127 (16 columns, 8 rows), the same grid is shared by several dungeons.
	/// RAM addresses: https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda/RAM_map and
	/// https://datacrystal.tcrf.net/wiki/The_Legend_of_Zelda/Dungeon_Data (copied to $6B7E in RAM)
	/// </summary>
	public class ZeldaDungeonMap
	{
		private const int Columns = 16;
		private const int Rows = 8;
		private const int RoomCount = Columns * Rows;
		private const int VisibleColumns = 8;

		private const int CurrentRoom = 0xEB;
		private const int RoomFlags = 0x6FF; //128 bytes for levels 1 to 6, followed by 128 bytes for levels 7 to 9
		private const int VisitedFlag = 0x20; //The lower 4 bits are the doors that were opened (up, down, left, right)

		private const int LevelDataStart = 0x87E; //$687E
		private const int VerticalDoors = 0; //Bits 5-7: up, bits 2-4: down
		private const int HorizontalDoors = 0x80; //Bits 5-7: left, bits 2-4: right
		private const int LevelInfo = 0x6BAB - 0x687E;
		private const int ColumnShift = LevelInfo;
		private const int EntranceRoom = LevelInfo + 2;
		private const int TriforceRoom = LevelInfo + 3;
		private const int LevelNumber = LevelInfo + 6;
		private const int RoomMask = LevelInfo + 0x12; //1 byte per column, 1 bit per room
		private const int LevelDataSize = RoomMask + Columns;

		private const int Up = 8;
		private const int Down = 4;
		private const int Left = 2;
		private const int Right = 1;
		private static readonly (int Flag, int X, int Y)[] Directions = { (Up, 0, -1), (Down, 0, 1), (Left, -1, 0), (Right, 1, 0) };

		private readonly byte[] _levelData = new byte[LevelDataSize];
		private int[] _state = Array.Empty<int>();
		private bool[] _rooms = new bool[RoomCount]; //Rooms that are part of the current dungeon
		private bool _hasLevelData;
		private bool _hasDoors;
		private int _level;
		private int _firstColumn;
		private int _linkRoom = -1;

		public bool Update(int level)
		{
			byte[] room = new byte[1];
			byte[] flags = new byte[RoomCount];
			uint flagOffset = (uint)(RoomFlags + (level >= 7 ? RoomCount : 0));
			if(!EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, CurrentRoom, room, 1) || !EmuApi.ReadConsoleMemory(MemoryType.NesInternalRam, flagOffset, flags, RoomCount)) {
				return false;
			}

			byte[] previousData = (byte[])_levelData.Clone();
			bool hasLevelData = level > 0 && ReadLevelData() && _levelData[LevelNumber] == level;
			if(level != _level) {
				_linkRoom = -1;
			}
			if(level > 0 && (level != _level || hasLevelData != _hasLevelData || !_levelData.AsSpan().SequenceEqual(previousData))) {
				_hasLevelData = hasLevelData && FindRooms();
				_hasDoors = _hasLevelData && AreDoorsValid();
			}
			_level = level;

			int current = room[0] & 0x7F;
			if(level > 0 && !_hasLevelData && (flags[current] & VisitedFlag) != 0) {
				//Unknown version of the game: only show the visited rooms that are next to each other
				_rooms = GetConnectedRooms(current, flags);
			}
			if(level == 0 || _rooms[current]) {
				//The position is unchanged in underground passages, which are not on the map
				_linkRoom = current;
			}
			if(level > 0) {
				UpdateFirstColumn();
			}

			int[] state = flags.Select((f, i) => _rooms[i] ? f & 0x2F : 0).Append(_linkRoom).Append(level).Append(_hasLevelData ? 1 : 0).ToArray();
			if(state.AsSpan().SequenceEqual(_state)) {
				return false;
			}
			_state = state;
			return true;
		}

		private bool ReadLevelData()
		{
			return (
				EmuApi.ReadConsoleMemory(MemoryType.NesSaveRam, LevelDataStart, _levelData, LevelDataSize) ||
				EmuApi.ReadConsoleMemory(MemoryType.NesWorkRam, LevelDataStart, _levelData, LevelDataSize)
			);
		}

		/// <summary>
		/// Finds the rooms of the dungeon. The layout of the data (bit order and column shift) is
		/// determined by checking which one matches the doors and the important rooms.
		/// </summary>
		private bool FindRooms()
		{
			int entrance = _levelData[EntranceRoom] & 0x7F;
			int triforce = _levelData[TriforceRoom] & 0x7F;
			int shift = _levelData[ColumnShift];

			double bestScore = 0;
			foreach(int offset in new[] { 0, shift, -shift }) {
				foreach(bool reversed in new[] { false, true }) {
					bool[] rooms = new bool[RoomCount];
					for(int i = 0; i < RoomCount; i++) {
						int row = i / Columns;
						int column = (i + offset) & (Columns - 1);
						rooms[i] = ((_levelData[RoomMask + column] >> (reversed ? row : 7 - row)) & 1) != 0;
					}

					if(!rooms[entrance] || !rooms[triforce]) {
						continue;
					}

					double score = GetMatchingDoors(rooms);
					if(score > bestScore) {
						bestScore = score;
						_rooms = rooms;
					}
				}
			}
			return bestScore > 0;
		}

		/// <summary>Returns the proportion of doors that lead to another room of the same dungeon</summary>
		private double GetMatchingDoors(bool[] rooms)
		{
			int total = 1;
			int valid = 1;
			for(int i = 0; i < RoomCount; i++) {
				foreach((int flag, int x, int y) in Directions) {
					int neighbor = GetNeighbor(i, x, y);
					if(rooms[i] && neighbor >= 0 && GetDoorType(i, flag) != 1) {
						total++;
						valid += rooms[neighbor] ? 1 : 0;
					}
				}
			}
			return (double)valid / total;
		}

		/// <summary>Both sides of a door must match, otherwise the data doesn't contain doors</summary>
		private bool AreDoorsValid()
		{
			int total = 0;
			int valid = 0;
			for(int i = 0; i < RoomCount; i++) {
				foreach((int flag, int x, int y) in Directions.Where(d => d.Flag is Down or Right)) {
					int neighbor = GetNeighbor(i, x, y);
					if(_rooms[i] && neighbor >= 0 && _rooms[neighbor]) {
						total++;
						valid += (GetDoorType(i, flag) == 1) == (GetDoorType(neighbor, flag == Down ? Up : Left) == 1) ? 1 : 0;
					}
				}
			}
			return total > 0 && valid >= total * 0.7;
		}

		private static bool[] GetConnectedRooms(int start, byte[] flags)
		{
			bool[] rooms = new bool[RoomCount];
			Stack<int> stack = new();
			stack.Push(start);
			while(stack.Count > 0) {
				int room = stack.Pop();
				if(rooms[room]) {
					continue;
				}
				rooms[room] = true;
				foreach((_, int x, int y) in Directions) {
					int neighbor = GetNeighbor(room, x, y);
					if(neighbor >= 0 && (flags[neighbor] & VisitedFlag) != 0) {
						stack.Push(neighbor);
					}
				}
			}
			return rooms;
		}

		private static int GetNeighbor(int room, int x, int y)
		{
			int column = room % Columns + x;
			int row = room / Columns + y;
			return column is >= 0 and < Columns && row is >= 0 and < Rows ? row * Columns + column : -1;
		}

		/// <summary>0: open, 1: wall, 2-3: wall that can be walked through, 4: can be bombed, 5-6: locked, 7: opens when the room is cleared</summary>
		private int GetDoorType(int room, int direction)
		{
			int value = _levelData[(direction is Up or Down ? VerticalDoors : HorizontalDoors) + room];
			return (value >> (direction is Up or Left ? 5 : 2)) & 7;
		}

		private bool IsDoorVisible(int room, int direction)
		{
			return GetDoorType(room, direction) is 0 or 7 || (_state[room] & direction) != 0;
		}

		/// <summary>Dungeons are at most 8 columns wide, center them in the visible area</summary>
		private void UpdateFirstColumn()
		{
			List<int> columns = Enumerable.Range(0, RoomCount).Where(i => _rooms[i]).Select(i => i % Columns).ToList();
			if(columns.Count > 0) {
				_firstColumn = (columns.Min() + columns.Max() + 1 - VisibleColumns) / 2;
			}
		}

		public void Draw(DrawingContext context, Rect area, bool hasMap, bool hasCompass)
		{
			if(_state.Length == 0) {
				return;
			}

			using DrawingContext.PushedState options = context.PushRenderOptions(new RenderOptions() { EdgeMode = EdgeMode.Aliased });
			IBrush link = NesSprite.GetBrush(0x29);
			if(_level == 0) {
				//Same as the game: only the position is known in Hyrule
				Size screen = new(area.Width / Columns, area.Height / Rows);
				context.FillRectangle(NesSprite.GetBrush(0x00), area);
				context.FillRectangle(link, new Rect(area.X + (_linkRoom % Columns) * screen.Width, area.Y + (_linkRoom / Columns) * screen.Height, screen.Width, screen.Height).Deflate(1));
				return;
			}

			IBrush unvisited = NesSprite.GetBrush(0x17);
			context.FillRectangle(NesSprite.GetBrush(0x27), area);
			for(int i = 0; i < RoomCount; i++) {
				bool visited = (_state[i] & VisitedFlag) != 0;
				if(!_rooms[i] || (!visited && !hasMap)) {
					continue;
				}

				Rect cell = GetCell(area, i);
				Rect room = cell.Deflate(new Thickness(cell.Width / 8, cell.Height / 8));
				context.FillRectangle(visited ? Brushes.Black : unvisited, room);
				if(visited && _hasDoors) {
					DrawDoors(context, i, cell, room);
				}
			}

			int triforce = _levelData[TriforceRoom] & 0x7F;
			if(hasCompass && _hasLevelData) {
				Rect cell = GetCell(area, triforce);
				context.FillRectangle(Brushes.Black, cell.Deflate(new Thickness(cell.Width * 0.18, cell.Height * 0.18)));
				DrawDot(context, area, triforce, NesSprite.GetBrush(0x16));
			}
			if(_linkRoom >= 0) {
				DrawDot(context, area, _linkRoom, link);
			}
		}

		private void DrawDoors(DrawingContext context, int room, Rect cell, Rect inside)
		{
			double width = cell.Width / 4;
			double height = cell.Height / 4;
			foreach((int flag, _, _) in Directions) {
				if(IsDoorVisible(room, flag)) {
					context.FillRectangle(Brushes.Black, flag switch {
						Up => new Rect(cell.Center.X - width / 2, cell.Y, width, inside.Y - cell.Y),
						Down => new Rect(cell.Center.X - width / 2, inside.Bottom, width, cell.Bottom - inside.Bottom),
						Left => new Rect(cell.X, cell.Center.Y - height / 2, inside.X - cell.X, height),
						_ => new Rect(inside.Right, cell.Center.Y - height / 2, cell.Right - inside.Right, height)
					});
				}
			}
		}

		private void DrawDot(DrawingContext context, Rect area, int room, IBrush brush)
		{
			Rect cell = GetCell(area, room);
			context.FillRectangle(brush, cell.Deflate(new Thickness(cell.Width * 0.3, cell.Height * 0.3)));
		}

		private Rect GetCell(Rect area, int room)
		{
			double width = area.Width / VisibleColumns;
			double height = area.Height / Rows;
			return new Rect(area.X + (room % Columns - _firstColumn) * width, area.Y + (room / Columns) * height, width, height);
		}
	}
}
