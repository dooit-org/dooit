from pytest import raises
from textual.widgets import ContentSwitcher
from dooit.api import Workspace
from dooit.api.exceptions import NoNodeError
from dooit.ui.tui import Dooit
from dooit.ui.widgets.trees.todos_tree import TodosTree
from tests.test_ui.ui_base import run_pilot


async def test_workspaces_tree():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)

        wtree = app.workspace_tree

        assert len(wtree._options) == 0

        # basic addition
        wtree.add_workspace()
        wtree.add_workspace()
        wtree.add_workspace()
        w = wtree.add_workspace()

        assert len(wtree._options) == 4

        # highlights
        wtree.highlight_id(w)
        assert wtree.highlighted == 3  # n-1

        await pilot.pause()

        current = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert current is not None
        assert current.id == TodosTree(wtree.current_model).id

        wtree.toggle_expand_parent()
        assert wtree.highlighted == 3  # no change

        # child nodes
        w = wtree.add_child_node()
        assert len(wtree._options) == 5
        assert wtree.highlighted == 4

        # nested nodes
        wtree.toggle_expand()
        assert len(wtree._options) == 5

        wtree.toggle_expand_parent()
        assert len(wtree._options) == 4

        wtree.toggle_expand()
        assert len(wtree._options) == 5


async def test_base_addition():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)

        wtree = app.workspace_tree

        wtree.add_sibling()
        assert wtree.highlighted == 0
        await pilot.press("escape")
        await pilot.pause()

        wtree.add_sibling()
        assert wtree.highlighted == 1


async def test_workspace_remove_cancelled():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press("escape")
        wtree.add_sibling()
        await pilot.press("escape")

        w1 = wtree.current_model

        current = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert current is not None
        assert current.id == TodosTree(w1).id

        wtree.remove_node()
        await pilot.pause()
        await pilot.press("n")
        await pilot.pause()

        w2 = wtree.current_model
        current = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert current is not None
        assert current.id == TodosTree(w2).id

        assert w1.id == w2.id


async def test_workspace_remove():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press("escape")
        wtree.add_sibling()
        await pilot.press("escape")

        w1 = wtree.current_model

        current = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert current is not None
        assert current.id == TodosTree(w1).id

        wtree.remove_node()
        await pilot.pause()
        await pilot.press("y")
        await pilot.pause()

        w2 = wtree.current_model
        current = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert current is not None
        assert current.id == TodosTree(w2).id

        assert w1.id != w2.id


async def test_no_node_error():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        with raises(NoNodeError):
            wtree.remove_node()


async def test_shifts_single_item():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press("escape")

        wtree.shift_up()
        await pilot.pause()

        assert wtree.highlighted == 0

        wtree.shift_down()
        await pilot.pause()

        assert wtree.highlighted == 0


async def test_shifts():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press("escape")
        wtree.add_sibling()
        await pilot.press("escape")
        wtree.highlighted = 0

        # shift up with first index
        wtree.shift_up()
        await pilot.pause()

        assert wtree.highlighted == 0

        # shift down with first index
        wtree.shift_down()
        await pilot.pause()

        assert wtree.highlighted == 1

        # shift down with last index
        wtree.shift_down()
        await pilot.pause()

        assert wtree.highlighted == 1

        # shift down with last index
        wtree.shift_up()
        await pilot.pause()

        assert wtree.highlighted == 0


async def test_cursor_movements():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press("escape")

        wtree.add_sibling()
        await pilot.press("escape")

        assert wtree.highlighted == 1

        wtree.action_cursor_down()
        assert wtree.highlighted == 1

        wtree.action_cursor_up()
        assert wtree.highlighted == 0

        wtree.action_cursor_up()
        assert wtree.highlighted == 0

        wtree.action_cursor_down()
        assert wtree.highlighted == 1

        # clicking should not affect the highlight
        for x in range(5):
            for y in range(5):
                await pilot.click(wtree, offset=(x, y))
                assert wtree.highlighted == 1


async def test_add_sibling_while_editing():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        # await pilot.press("escape") # Dont stop editing

        wtree.add_sibling()
        await pilot.press("escape")
        assert wtree.highlighted == 0

        assert len(wtree._options) == 1


async def test_yank_and_paste_workspace():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        # Create first workspace
        wtree.add_sibling()
        await pilot.press(*list("workspace 1"))
        await pilot.press("escape")

        # Create child workspace to test nested cloning
        wtree.add_child_node()
        await pilot.press(*list("child workspace"))
        await pilot.press("escape")

        # Go back to parent
        wtree.action_cursor_up()
        await pilot.pause()

        # Add a todo to the workspace
        app.api.switch_focus()
        await pilot.pause()

        tree = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert isinstance(tree, TodosTree)

        tree.add_sibling()
        await pilot.press(*list("todo in workspace"))
        await pilot.press("escape")
        assert tree.option_count == 1

        # Switch back to workspace tree
        app.api.switch_focus()
        await pilot.pause()

        # Yank the workspace
        await pilot.press("Y")
        await pilot.pause()

        # Paste it
        await pilot.press("p")
        await pilot.pause()

        # Check that the workspace was cloned
        assert wtree.option_count == 3

        # Verify child workspace was cloned
        wtree.toggle_expand()
        await pilot.pause()
        assert wtree.option_count == 4

        # Check that todo was cloned by switching to todo tree
        app.api.switch_focus()
        await pilot.pause()

        tree = app.screen.query_one(
            "#todo_switcher", expect_type=ContentSwitcher
        ).visible_content
        assert isinstance(tree, TodosTree)

        assert tree.option_count == 1


async def test_add_todo_after_deleting_highest_id_workspace():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press(*list("ws1"))
        await pilot.press("escape")
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("ws2"))
        await pilot.press("escape")
        await pilot.pause()

        ws2 = wtree.current_model
        deleted_id = ws2.id
        deleted_uuid = ws2.uuid

        wtree.remove_node()
        await pilot.pause()
        await pilot.press("y")
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("ws3"))
        await pilot.press("escape")
        await pilot.pause()

        ws3 = wtree.current_model
        assert ws3.id == deleted_id
        assert ws3.uuid == deleted_uuid

        app.api.switch_focus()
        await pilot.pause()

        tree = app.api.vars.todos_tree
        assert isinstance(tree, TodosTree)
        assert tree.display is True
        assert tree.model is ws3

        tree.add_sibling()
        await pilot.press(*list("new todo"))
        await pilot.press("escape")
        await pilot.pause()

        assert tree.option_count == 1
        assert tree.current_model.description == "new todo"

        reloaded = Workspace.from_id(ws3.uuid)
        assert len(reloaded.todos) == 1
        assert reloaded.todos[0].description == "new todo"


async def test_switching_live_workspaces_reuses_cached_todos_tree():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press(*list("ws1"))
        await pilot.press("escape")
        await pilot.pause()

        tree1 = app.api.vars.todos_tree
        assert isinstance(tree1, TodosTree)

        app.api.switch_focus()
        await pilot.pause()
        tree1.add_sibling()
        await pilot.press(*list("todo in ws1"))
        await pilot.press("escape")
        await pilot.pause()

        app.api.switch_focus()
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("ws2"))
        await pilot.press("escape")
        await pilot.pause()

        tree2 = app.api.vars.todos_tree
        assert isinstance(tree2, TodosTree)
        assert tree1 is not tree2

        wtree.action_cursor_up()
        await pilot.pause()
        tree1_again = app.api.vars.todos_tree
        assert tree1_again is tree1
        assert tree1_again.option_count == 1

        wtree.action_cursor_down()
        await pilot.pause()
        assert app.api.vars.todos_tree is tree2


async def test_delete_only_workspace_and_recreate():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree
        switcher = app.screen.query_one("#todo_switcher", expect_type=ContentSwitcher)

        wtree.add_sibling()
        await pilot.press(*list("only ws"))
        await pilot.press("escape")
        await pilot.pause()

        deleted_id = wtree.current_model.id

        app.api.switch_focus()
        await pilot.pause()
        old_tree = app.api.vars.todos_tree
        assert isinstance(old_tree, TodosTree)
        old_tree.add_sibling()
        await pilot.press(*list("old todo"))
        await pilot.press("escape")
        await pilot.pause()

        app.api.switch_focus()
        await pilot.pause()
        wtree.remove_node()
        await pilot.pause()
        await pilot.press("y")
        await pilot.pause()

        assert switcher.current == "dooit-dashboard"
        assert switcher.visible_content is not None
        assert switcher.visible_content.id == "dooit-dashboard"
        assert app.api.vars.todos_tree is None
        assert app.api.vars.current_workspace is None
        assert app.api.vars.current_todo is None

        wtree.add_sibling()
        await pilot.press(*list("recreated ws"))
        await pilot.press("escape")
        await pilot.pause()

        new_ws = wtree.current_model
        assert new_ws.id == deleted_id

        tree = app.api.vars.todos_tree
        assert isinstance(tree, TodosTree)
        assert tree is not old_tree
        assert tree.display is True
        assert tree.model is new_ws
        assert tree.option_count == 0

        app.api.switch_focus()
        await pilot.pause()
        tree.add_sibling()
        await pilot.press(*list("fresh todo"))
        await pilot.press("escape")
        await pilot.pause()

        assert tree.option_count == 1
        reloaded = Workspace.from_id(new_ws.uuid)
        assert len(reloaded.todos) == 1
        assert reloaded.todos[0].description == "fresh todo"


async def test_delete_child_workspace_and_recreate():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press(*list("parent"))
        await pilot.press("escape")
        await pilot.pause()
        parent_tree = app.api.vars.todos_tree
        assert isinstance(parent_tree, TodosTree)

        wtree.add_child_node()
        await pilot.press(*list("child"))
        await pilot.press("escape")
        await pilot.pause()

        child_id = wtree.current_model.id
        child_tree = app.api.vars.todos_tree
        assert isinstance(child_tree, TodosTree)

        wtree.remove_node()
        await pilot.pause()
        await pilot.press("y")
        await pilot.pause()

        assert app.api.vars.todos_tree is parent_tree

        wtree.add_child_node()
        await pilot.press(*list("new child"))
        await pilot.press("escape")
        await pilot.pause()

        new_child = wtree.current_model
        assert new_child.id == child_id

        new_child_tree = app.api.vars.todos_tree
        assert isinstance(new_child_tree, TodosTree)
        assert new_child_tree is not child_tree
        assert new_child_tree.display is True
        assert new_child_tree.model is new_child

        app.api.switch_focus()
        await pilot.pause()
        new_child_tree.add_sibling()
        await pilot.press(*list("child todo"))
        await pilot.press("escape")
        await pilot.pause()

        reloaded = Workspace.from_id(new_child.uuid)
        assert len(reloaded.todos) == 1
        assert reloaded.todos[0].description == "child todo"


async def test_delete_parent_workspace_cascades_child_cache_and_recreate():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree
        switcher = app.screen.query_one("#todo_switcher", expect_type=ContentSwitcher)

        wtree.add_sibling()
        await pilot.press(*list("parent"))
        await pilot.press("escape")
        await pilot.pause()

        wtree.add_child_node()
        await pilot.press(*list("child"))
        await pilot.press("escape")
        await pilot.pause()
        child_id = wtree.current_model.id

        wtree.action_cursor_up()
        await pilot.pause()

        wtree.remove_node()
        await pilot.pause()
        await pilot.press("y")
        await pilot.pause()

        assert switcher.current == "dooit-dashboard"
        assert app.api.vars.todos_tree is None

        wtree.add_sibling()
        await pilot.press(*list("new1"))
        await pilot.press("escape")
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("new2"))
        await pilot.press("escape")
        await pilot.pause()

        new2 = wtree.current_model
        assert new2.id == child_id
        assert Workspace.from_id(new2.uuid).description == "new2"

        app.api.switch_focus()
        await pilot.pause()
        tree = app.api.vars.todos_tree
        assert isinstance(tree, TodosTree)
        assert tree.model is new2

        tree.add_sibling()
        await pilot.press(*list("todo after cascade"))
        await pilot.press("escape")
        await pilot.pause()

        reloaded = Workspace.from_id(new2.uuid)
        assert len(reloaded.todos) == 1
        assert reloaded.todos[0].description == "todo after cascade"


async def test_workspace_dropped_directly_replaces_stale_cached_todos_tree():
    async with run_pilot() as pilot:
        app = pilot.app
        assert isinstance(app, Dooit)
        wtree = app.workspace_tree

        wtree.add_sibling()
        await pilot.press(*list("ws1"))
        await pilot.press("escape")
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("ws2"))
        await pilot.press("escape")
        await pilot.pause()

        ws2 = wtree.current_model
        deleted_id = ws2.id
        stale_tree = app.api.vars.todos_tree
        assert isinstance(stale_tree, TodosTree)

        ws2.drop()
        wtree.force_refresh()
        await pilot.pause()

        wtree.add_sibling()
        await pilot.press(*list("ws3"))
        await pilot.press("escape")
        await pilot.pause()

        ws3 = wtree.current_model
        assert ws3.id == deleted_id

        fresh_tree = app.api.vars.todos_tree
        assert isinstance(fresh_tree, TodosTree)
        assert fresh_tree is not stale_tree
        assert fresh_tree.display is True
        assert fresh_tree.model is ws3

        app.api.switch_focus()
        await pilot.pause()
        fresh_tree.add_sibling()
        await pilot.press(*list("todo after drop"))
        await pilot.press("escape")
        await pilot.pause()

        reloaded = Workspace.from_id(ws3.uuid)
        assert len(reloaded.todos) == 1
        assert reloaded.todos[0].description == "todo after drop"
