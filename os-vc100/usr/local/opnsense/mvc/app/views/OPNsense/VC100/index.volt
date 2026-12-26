<style>
    .vc100-nav-bar {
        display: flex;
        align-items: flex-end;
        justify-content: space-between;
        border-bottom: 1px solid #ddd;
        margin-bottom: 0;
        gap: 8px;
    }
    #vc100-tabs {
        display: flex;
        flex-wrap: nowrap;
        border-bottom: 0;
        margin-bottom: -1px;
    }
    #vc100-tabs > li > a {
        padding: 8px 12px;
        white-space: nowrap;
        font-size: 13px;
    }
    #vc100-tabs .dropdown-menu {
        min-width: 128px;
        margin-top: 0;
    }
    #vc100-tabs .dropdown-menu > li > a {
        padding: 6px 14px;
        font-size: 13px;
    }
    .vc100-nav-tools {
        padding-bottom: 5px;
        flex-shrink: 0;
    }
    .vc100-stage {
        width: 100%;
        height: calc(100vh - 175px);
        min-height: 700px;
        background: #f4f4f2;
        overflow: hidden;
    }
    .vc100-stage iframe {
        width: 100%;
        height: 100%;
        border: 0;
        display: block;
    }
    @media (max-width: 767px) {
        .vc100-nav-bar {
            flex-wrap: wrap;
            align-items: center;
            gap: 4px;
            padding: 4px 6px 6px;
        }
        #vc100-tabs {
            flex-wrap: wrap;
            width: 100%;
            margin-bottom: 0;
            gap: 4px;
        }
        #vc100-tabs > li > a {
            padding: 6px 9px;
            font-size: 12px;
            border-radius: 4px;
            border: 1px solid #e2e2e2;
            margin-right: 0;
        }
        #vc100-tabs > li.active > a,
        #vc100-tabs > li.active > a:hover,
        #vc100-tabs > li.active > a:focus {
            border-color: #c94c0e;
        }
        .vc100-nav-tools {
            width: 100%;
            text-align: right;
            padding-bottom: 0;
        }
        .vc100-stage {
            height: calc(100dvh - 155px);
            min-height: 540px;
            -webkit-overflow-scrolling: touch;
        }
    }
</style>

<script>
    $(document).ready(function() {
        if (!window.location.hash) {
            if (document.documentElement.scrollTop > 0) document.documentElement.scrollTop = 0;
            requestAnimationFrame(function() {
                if (document.documentElement.scrollTop > 0) document.documentElement.scrollTop = 0;
            });
        }
        var data_get_map = {'frm_GeneralSettings': "/api/vc100/settings/get"};
        mapDataToFormUI(data_get_map).done(function() {
            formatTokenizersUI();
            $('.selectpicker').selectpicker('refresh');
        });
        updateServiceControlUI('vc100');

        $('#vc100-tabs a[data-nav]').on('click', function(e) {
            e.preventDefault();
            $('#vc100-tabs li').removeClass('active');
            var $li = $(this).closest('li');
            $li.addClass('active');
            var $parentDrop = $li.parents('li.dropdown');
            if ($parentDrop.length) {
                $parentDrop.addClass('active');
            }
            var nav = $(this).data('nav');
            var path = $(this).data('path') || '';
            if (nav === '__settings__') {
                $('#vc100-app-pane').hide();
                $('#vc100-settings-pane').show();
            } else {
                $('#vc100-settings-pane').hide();
                $('#vc100-app-pane').show();
                var f = document.getElementById('vc100AppFrame');
                if (f && f.contentWindow) {
                    f.contentWindow.postMessage({ type: 'vc100-nav', label: nav, path: path }, window.location.origin);
                }
            }
        });

        $('#vc100-reload-btn').on('click', function() {
            var f = document.getElementById('vc100AppFrame');
            if (f) f.src = '/ui/vc100/proxy/app?_t=' + Date.now();
        });

        $("#saveAct").click(function() {
            $("#saveAct_progress").addClass("fa fa-spinner fa-pulse");
            saveFormToEndpoint("/api/vc100/settings/set", 'frm_GeneralSettings', function() {
                ajaxCall("/api/vc100/service/reconfigure", {}, function() {
                    $("#saveAct_progress").removeClass("fa fa-spinner fa-pulse");
                    updateServiceControlUI('vc100');
                    var f = document.getElementById('vc100AppFrame');
                    if (f) setTimeout(function() { f.src = '/ui/vc100/proxy/app?_t=' + Date.now(); }, 1500);
                });
            }, true, function() {
                $("#saveAct_progress").removeClass("fa fa-spinner fa-pulse");
            });
        });
    });
</script>

<div class="vc100-nav-bar">
    <ul class="nav nav-tabs" id="vc100-tabs">
        <li class="active"><a href="#" data-nav="总览" data-path="/"><i class="fa fa-dashboard"></i> 总览</a></li>
        <li class="dropdown">
            <a class="dropdown-toggle" data-toggle="dropdown" href="#"><i class="fa fa-wifi"></i> AP <span class="caret"></span></a>
            <ul class="dropdown-menu">
                <li><a href="#" data-nav="列表" data-path="/aps"><i class="fa fa-list fa-fw"></i> AP 列表</a></li>
                <li><a href="#" data-nav="射频" data-path="/aps?view=radios"><i class="fa fa-sliders fa-fw"></i> 射频</a></li>
                <li><a href="#" data-nav="信道" data-path="/aps?view=channels"><i class="fa fa-bullseye fa-fw"></i> 信道</a></li>
            </ul>
        </li>
        <li class="dropdown">
            <a class="dropdown-toggle" data-toggle="dropdown" href="#"><i class="fa fa-laptop"></i> 设备 <span class="caret"></span></a>
            <ul class="dropdown-menu">
                <li><a href="#" data-nav="在线" data-path="/clients"><i class="fa fa-circle text-success fa-fw"></i> 在线设备</a></li>
                <li><a href="#" data-nav="全部" data-path="/clients?view=all"><i class="fa fa-users fa-fw"></i> 全部设备</a></li>
            </ul>
        </li>
        <li><a href="#" data-nav="Wi-Fi" data-path="/wifi"><i class="fa fa-signal"></i> Wi-Fi</a></li>
        <li><a href="#" data-nav="漫游" data-path="/roaming"><i class="fa fa-exchange"></i> 漫游</a></li>
        <li><a href="#" data-nav="事件" data-path="/events"><i class="fa fa-list-alt"></i> 事件</a></li>
        <li class="dropdown">
            <a class="dropdown-toggle" data-toggle="dropdown" href="#"><i class="fa fa-wrench"></i> 系统 <span class="caret"></span></a>
            <ul class="dropdown-menu">
                <li><a href="#" data-nav="配置" data-path="/system"><i class="fa fa-history fa-fw"></i> 配置修订</a></li>
                <li><a href="#" data-nav="定时" data-path="/system?view=schedules"><i class="fa fa-clock-o fa-fw"></i> 定时任务</a></li>
                <li><a href="#" data-nav="固件" data-path="/system?view=firmware"><i class="fa fa-upload fa-fw"></i> 固件升级</a></li>
                <li><a href="#" data-nav="令牌" data-path="/system?view=tokens"><i class="fa fa-key fa-fw"></i> 管理令牌</a></li>
            </ul>
        </li>
        <li><a href="#" data-nav="__settings__"><i class="fa fa-cog"></i> 服务设置</a></li>
    </ul>
    <div class="vc100-nav-tools">
        <button type="button" id="vc100-reload-btn" class="btn btn-xs btn-default"><i class="fa fa-refresh"></i> 刷新</button>
    </div>
</div>

<div class="tab-content content-box" style="padding: 0;">
    <div id="vc100-app-pane">
        <div class="vc100-stage">
            <iframe id="vc100AppFrame" src="/ui/vc100/proxy/app"></iframe>
        </div>
    </div>
    <div id="vc100-settings-pane" style="display: none; padding: 14px;">
        {{ partial("layout_partials/base_form", ['fields': generalForm, 'id': 'frm_GeneralSettings']) }}
        <div class="col-md-12">
            <hr/>
            <button class="btn btn-primary" id="saveAct" type="button">
                <b>{{ lang._('Apply') }}</b> <i id="saveAct_progress"></i>
            </button>
            <br/><br/>
        </div>
    </div>
</div>